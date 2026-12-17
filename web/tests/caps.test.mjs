// T23 (D60): the browser's report of what it plays (`src/lib/caps.ts`),
// run with `npm test` under plain Node (its type stripping reads the .ts).
// The browser's answers are stood in for.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { AUDIO_CODECS, VIDEO_CODECS, probe } from '../src/lib/caps.ts';

const mp4 = (codec) => `video/mp4; codecs="${codec}"`;
const mp4Audio = (codec) => `audio/mp4; codecs="${codec}"`;

test('HEVC in HLS also needs an efficient decoder to opt in', async () => {
  const a = browser({ mse: [mp4(VIDEO_CODECS.hevc.eight)], files: [] });
  assert.equal((await probe(a)).hardware_hevc, undefined);
  assert.equal((await probe({ ...a, efficientHevc: async () => true })).hardware_hevc, true);
});

/** A stand-in browser. `mse` is the set of types MSE accepts (null:
 *  no MSE); `probably` the types `canPlayType` is sure of; `files` the
 *  types MediaCapabilities plays as files (null: no MediaCapabilities);
 *  `hdr` the `type|transfer` pairs it decodes as HDR. */
function browser({ mse, probably = [], files, hdr = [], hdrScreen = false, maybe = [] }) {
  const sure = new Set(probably);
  const unsure = new Set(maybe);
  return {
    mse: (type) => (mse === null ? null : new Set(mse).has(type)),
    canPlay: (type) => (sure.has(type) ? 'probably' : unsure.has(type) ? 'maybe' : ''),
    decodes: async (config) => {
      if (files === null) return null;
      const video = config.video;
      if (config.type === 'file') return new Set(files).has((video ?? config.audio).contentType);
      return new Set(hdr).has(`${video.contentType}|${video.transferFunction}`);
    },
    hdrScreen,
  };
}

// HeadlessChrome 158 on Linux with no GPU, as T23 measured it: no HEVC
// or Dolby Vision; H.264, VP9 and AV1 at 8 and 10 bits; in MP4 under MSE,
// AAC, Opus and FLAC but not MP3 or Vorbis; MP3 plays from an MP4 file,
// and VP8 and Vorbis from WebM.
const decodedVideo = ['avc1.640028', 'avc1.6E0028', 'vp09.00.40.08', 'vp09.02.40.10', 'av01.0.08M.08', 'av01.0.08M.10'];
const webm = [
  'video/webm; codecs="vp8"',
  'video/webm; codecs="vp09.00.40.08"',
  'video/webm; codecs="av01.0.08M.08"',
  'audio/webm; codecs="opus"',
  'audio/webm; codecs="vorbis"',
];
const chromium = browser({
  mse: [...decodedVideo.map(mp4), ...['mp4a.40.2', 'opus', 'flac'].map(mp4Audio), ...webm],
  files: [
    ...decodedVideo.map(mp4),
    ...['mp4a.40.2', 'mp4a.6B', 'opus', 'flac'].map(mp4Audio),
    ...webm,
  ],
});

test("the measured Chromium's report", async () => {
  assert.deepEqual(await probe(chromium), {
    direct: [
      { container: 'mp4', video: ['h264', 'vp9', 'av1'], audio: ['aac', 'mp3', 'opus', 'flac'] },
      { container: 'webm', video: ['vp8', 'vp9', 'av1'], audio: ['opus', 'vorbis'] },
    ],
    hls: { video: ['h264', 'vp9', 'av1'], audio: ['aac', 'opus', 'flac'] },
    ten_bit: ['h264', 'vp9', 'av1'],
    hdr: [],
  });
});

test('HEVC is tested as hvc1, the tag the remux gives it', () => {
  assert.match(VIDEO_CODECS.hevc.eight, /^hvc1\./);
  assert.match(VIDEO_CODECS.hevc.ten, /^hvc1\./);
  // Every sound is tested as it would be in MP4.
  assert.equal(AUDIO_CODECS.eac3, 'ec-3');
});

test('without MSE or MediaCapabilities, canPlayType answers, and only "probably" counts', async () => {
  // An iPhone before iOS 17.1 plays HLS itself.
  const codecs = ['avc1.640028', 'hvc1.1.6.L120.90', 'hvc1.2.4.L120.90'];
  const sounds = ['mp4a.40.2', 'ac-3', 'ec-3'];
  const old = browser({
    mse: null,
    files: null,
    probably: [...codecs.map(mp4), ...sounds.map(mp4Audio)],
    maybe: [mp4Audio('flac'), mp4('vp09.00.40.08'), 'audio/webm; codecs="opus"'],
  });
  assert.deepEqual(await probe(old), {
    direct: [{ container: 'mp4', video: ['h264', 'hevc'], audio: ['aac', 'ac3', 'eac3'] }],
    hls: { video: ['h264', 'hevc'], audio: ['aac', 'ac3', 'eac3'] },
    ten_bit: ['hevc'],
    hdr: [],
  });
});

test('HDR is tested only on an HDR screen', async () => {
  const hevc = ['hvc1.1.6.L120.90', 'hvc1.2.4.L120.90', 'dvh1.05.06'];
  const safari = (hdrScreen) =>
    browser({
      mse: [...hevc.map(mp4), mp4Audio('mp4a.40.2')],
      files: [mp4('hvc1.1.6.L120.90'), mp4Audio('mp4a.40.2')],
      hdr: [`${mp4('hvc1.2.4.L120.90')}|pq`, `${mp4('hvc1.2.4.L120.90')}|hlg`],
      hdrScreen,
    });
  const shown = await probe(safari(true));
  assert.deepEqual(shown.hdr, ['hdr10', 'hlg', 'dolby_vision']);
  assert.deepEqual(shown.ten_bit, ['hevc']);
  assert.deepEqual((await probe(safari(false))).hdr, []);
  // HDR10 alone, and nothing without a 10-bit codec that carries HDR.
  const pqOnly = browser({
    mse: [mp4('av01.0.08M.08'), mp4('av01.0.08M.10')],
    files: [],
    hdr: [`${mp4('av01.0.08M.10')}|pq`],
    hdrScreen: true,
  });
  assert.deepEqual((await probe(pqOnly)).hdr, ['hdr10']);
  const eightBit = browser({ mse: [mp4('avc1.640028')], files: [], hdrScreen: true });
  assert.deepEqual((await probe(eightBit)).hdr, []);
});

test('Dolby Vision is claimed only for profile 5, which needs its own processing', async () => {
  // T29: the claim is tested with profile 5. A browser that takes profile 8
  // alone doesn't make it: profile 8 has a base layer that plays without
  // Dolby Vision.
  const hevc = ['hvc1.1.6.L120.90', 'hvc1.2.4.L120.90'];
  const hdr = [`${mp4('hvc1.2.4.L120.90')}|pq`];
  const profile8 = browser({ mse: [...hevc, 'dvh1.08.06'].map(mp4), files: [], hdr, hdrScreen: true });
  assert.deepEqual((await probe(profile8)).hdr, ['hdr10']);
  const profile5 = browser({ mse: [...hevc, 'dvh1.05.06'].map(mp4), files: [], hdr, hdrScreen: true });
  assert.deepEqual((await probe(profile5)).hdr, ['hdr10', 'dolby_vision']);
});

test('a container with no video that plays is left out', async () => {
  const report = await probe(
    browser({ mse: [mp4('avc1.640028')], files: [mp4('avc1.640028'), 'audio/webm; codecs="opus"'] }),
  );
  assert.deepEqual(
    report.direct.map((f) => f.container),
    ['mp4'],
  );
});
