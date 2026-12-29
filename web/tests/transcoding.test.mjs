// T1 (D67): how Server → Streaming shows the test of what can encode
// here (`src/lib/transcoding.ts`), run with `npm test` under plain Node.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  backendName,
  encodeSpeed,
  hardwareFamilies,
  reasonText,
  resultLine,
  seconds,
  sizesLine,
  speed,
  statusLabel,
} from '../src/lib/transcoding.ts';

test('a timed encode reads as times real time at 1080p (T11)', () => {
  assert.equal(speed(1920 * 1080 * 24 * 4.3), 'about 4.3× real time at 1080p');
  assert.equal(speed(1920 * 1080 * 12), 'about 0.5× real time at 1080p');
  assert.equal(speed(1920 * 1080 * 24 * 12.4), 'about 12× real time at 1080p');
});

test('backends have names for people, and unknown ones keep theirs', () => {
  assert.equal(backendName('software'), 'Software (the CPU)');
  assert.equal(backendName('nvenc'), 'NVIDIA NVENC');
  assert.equal(backendName('qsv'), 'Intel Quick Sync');
  assert.equal(backendName('rkmpp'), 'rkmpp');
});

test('each result has a label', () => {
  assert.equal(statusLabel('works'), 'Works');
  assert.equal(statusLabel('failed'), 'Failed');
  assert.equal(statusLabel('missing'), 'Not in this FFmpeg');
  assert.equal(statusLabel('later'), 'later');
});

test('times read in seconds', () => {
  assert.equal(seconds(40), 'under 0.1 s');
  assert.equal(seconds(310), '0.3 s');
  assert.equal(seconds(2_500), '2.5 s');
  assert.equal(seconds(9_940), '9.9 s');
  assert.equal(seconds(9_960), '10 s');
  assert.equal(seconds(12_400), '12 s');
});

test('what started a test', () => {
  assert.equal(reasonText('start'), 'when the server started');
  assert.equal(reasonText('admin'), 'when asked here');
  assert.equal(reasonText('timer'), 'timer');
});

test('the notice after Test again names each backend and its result', () => {
  assert.equal(resultLine([{ kind: 'software', status: 'works' }]), 'Software (the CPU) works.');
  assert.equal(
    resultLine([
      { kind: 'nvenc', status: 'failed' },
      { kind: 'vaapi', status: 'missing' },
      { kind: 'software', status: 'works' },
    ]),
    'NVIDIA NVENC failed; VA-API (Intel, AMD) is not in this FFmpeg; Software (the CPU) works.',
  );
  assert.equal(resultLine([]), 'No backends to test.');
});

test('hardware encoders group by family, in a fixed order', () => {
  // What Debian 13's FFmpeg 7.1 lists (T25), out of order.
  const listed = [
    'h264_vaapi',
    'av1_nvenc',
    'h264_nvenc',
    'hevc_nvenc',
    'hevc_vaapi',
    'h264_qsv',
    'hevc_vulkan',
    'h264_v4l2m2m',
  ];
  assert.deepEqual(hardwareFamilies(listed), [
    { family: 'NVIDIA NVENC', codecs: ['av1', 'h264', 'hevc'] },
    { family: 'Intel Quick Sync', codecs: ['h264'] },
    { family: 'VA-API', codecs: ['h264', 'hevc'] },
    { family: 'Vulkan', codecs: ['hevc'] },
    { family: 'V4L2', codecs: ['h264'] },
  ]);
  assert.deepEqual(hardwareFamilies([]), []);
  // A bare suffix, or a software encoder, is no family's.
  assert.deepEqual(hardwareFamilies(['_nvenc', 'libx264']), []);
});

test("Now Playing reads a conversion's speed and sizes (T8)", () => {
  assert.equal(encodeSpeed(null), 'Starting…');
  assert.equal(encodeSpeed(1.84), '1.8× real time');
  // Just under real time warns, even where rounding would show 1.0.
  assert.equal(encodeSpeed(0.96), '1.0× real time, slower than playback');
  assert.equal(encodeSpeed(1), '1.0× real time');
  assert.equal(encodeSpeed(12.4), '12× real time');
  assert.equal(sizesLine([]), '');
  assert.equal(sizesLine(['540p']), '540p');
  assert.equal(sizesLine(['540p', '1080p']), '540p and 1080p');
  assert.equal(sizesLine(['540p', '720p', '1080p']), '540p, 720p and 1080p');
  assert.equal(sizesLine(['hevc-540p', 'hevc-720p', 'hevc-1080p']), '540p, 720p and 1080p in HEVC');
  assert.equal(sizesLine(['540p', '1080p', 'hevc-540p']), '540p and 1080p, 540p in HEVC');
});
