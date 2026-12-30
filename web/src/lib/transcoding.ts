// The test of what can encode here (T1, D67), as Server → Streaming
// shows it. Free of the DOM and of imports, so `npm test` runs it under
// plain Node.
//
// The server tests at every start, and when an admin asks: FFmpeg's
// version and encoders, then one second of 1080p encoded through each
// backend and thrown away. Only a backend whose test passed is used.

const BACKENDS: Record<string, string> = {
  software: 'Software (the CPU)',
  nvenc: 'NVIDIA NVENC',
  qsv: 'Intel Quick Sync',
  vaapi: 'VA-API (Intel, AMD)',
  amf: 'AMD AMF',
  videotoolbox: 'Apple VideoToolbox',
};

/** A backend's name for people; an unknown kind as it is. */
export function backendName(kind: string): string {
  return BACKENDS[kind] ?? kind;
}

/** A backend's result for the table. */
export function statusLabel(status: string): string {
  switch (status) {
    case 'works':
      return 'Works';
    case 'failed':
      return 'Failed';
    case 'missing':
      return 'Not in this FFmpeg';
    default:
      return status;
  }
}

/** How long a test encode took: `0.3 s`, `2.5 s`, `12 s`. */
export function seconds(ms: number): string {
  if (ms < 100) return 'under 0.1 s';
  // From what would show as 10.0 s, whole seconds.
  if (ms >= 9_950) return `${Math.round(ms / 1000)} s`;
  return `${(ms / 1000).toFixed(1)} s`;
}

/** 1080p at 24 frames a second, in pixels a second. */
const P1080 = 1920 * 1080 * 24;

/** T11: a timed encode's speed, as times real time for one 1080p rung:
 *  `about 4.3× real time at 1080p`. */
export function speed(pixelsPerSec: number): string {
  const x = pixelsPerSec / P1080;
  return `about ${x >= 10 ? Math.round(x) : x.toFixed(1)}× real time at 1080p`;
}

const REASONS: Record<string, string> = {
  start: 'when the server started',
  admin: 'when asked here',
};

/** What started a test, for "Tested …, when the server started". */
export function reasonText(reason: string): string {
  return REASONS[reason] ?? reason;
}

/** One line for the notice after Test again: each backend and how it
 *  did, such as "Software (the CPU) works". */
export function resultLine(backends: { kind: string; status: string }[]): string {
  if (backends.length === 0) return 'No backends to test.';
  const parts = backends.map((b) => {
    const verb =
      b.status === 'works' ? 'works' : b.status === 'missing' ? 'is not in this FFmpeg' : 'failed';
    return `${backendName(b.kind)} ${verb}`;
  });
  return `${parts.join('; ')}.`;
}

/** FFmpeg's hardware encoder families, by the suffix of their names. */
const FAMILIES: [suffix: string, family: string][] = [
  ['_nvenc', 'NVIDIA NVENC'],
  ['_qsv', 'Intel Quick Sync'],
  ['_vaapi', 'VA-API'],
  ['_amf', 'AMD AMF'],
  ['_videotoolbox', 'Apple VideoToolbox'],
  ['_vulkan', 'Vulkan'],
  ['_mf', 'Media Foundation'],
  ['_v4l2m2m', 'V4L2'],
];

/** The hardware encoders FFmpeg lists, by family, in a fixed order:
 *  `h264_nvenc` and `hevc_nvenc` are NVIDIA NVENC's `h264` and `hevc`.
 *  A name of no known family is left out. */
export function hardwareFamilies(encoders: string[]): { family: string; codecs: string[] }[] {
  const families: { family: string; codecs: string[] }[] = [];
  for (const [suffix, family] of FAMILIES) {
    const codecs = encoders
      .filter((e) => e.endsWith(suffix) && e.length > suffix.length)
      .map((e) => e.slice(0, -suffix.length));
    if (codecs.length > 0) families.push({ family, codecs });
  }
  return families;
}

/** T8: a running conversion's speed from FFmpeg, as Now Playing shows
 *  it: `1.8× real time`, or a warning below real time. Null before its
 *  first report. */
export function encodeSpeed(x: number | null): string {
  if (x === null) return 'Starting…';
  const shown = x >= 10 ? `${Math.round(x)}` : x.toFixed(1);
  return x < 1 ? `${shown}× real time, slower than playback` : `${shown}× real time`;
}

/** T8: the sizes a conversion makes, smallest first: `540p and 1080p`.
 *  Those in HEVC, which the server calls `hevc-540p`, come last and say so. */
export function sizesLine(rungs: string[]): string {
  const list = (names: string[]) =>
    names.length <= 1 ? (names[0] ?? '') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`;
  const inHevc = (rung: string) => rung.startsWith('hevc-');
  const hevc = list(rungs.filter(inHevc).map((rung) => rung.slice('hevc-'.length)));
  return [list(rungs.filter((rung) => !inHevc(rung))), hevc && `${hevc} in HEVC`]
    .filter(Boolean)
    .join(', ');
}
