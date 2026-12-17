// T23 (D60): what this browser plays, tested on the browser itself and
// sent with playback-info, so the server plans from it rather than from
// one table for every browser.
//
// Names are ffprobe's, as the server's catalog stores them: `h264`,
// `hevc`, `aac`, `eac3` and so on. The containers are `mp4`, which the
// server matches to the catalog's `mov`, and `webm`. The shape is the
// server's `CapsReport` (ARCHITECTURE §4, "What a device reports"). No
// imports, so `npm test` runs it under plain Node.

/** What the browser plays, as playback-info's `POST` takes it. */
export interface CapsReport {
  hardware_hevc?: boolean;
  /** The containers it plays as files, each with the codecs that play
   *  in it. */
  direct: { container: string; video: string[]; audio: string[] }[];
  /** What it decodes in Parlour's HLS: fMP4 segments, so the sound is
   *  in MP4 there, whatever the file's container. */
  hls: { video: string[]; audio: string[] };
  /** The video codecs it decodes at 10 bits. */
  ten_bit: string[];
  /** The HDR formats it shows as HDR: `hdr10`, `hlg`, `dolby_vision`. */
  hdr: string[];
}

/** The browser's answers, as the probe asks for them. The tests stand in
 *  for it. */
export interface Answers {
  efficientHevc?: () => Promise<boolean>;
  /** Media Source Extensions' answer, as hls.js would get it, or null in
   *  a browser without them. */
  mse(type: string): boolean | null;
  /** `<video>.canPlayType`. */
  canPlay(type: string): string;
  /** `MediaCapabilities.decodingInfo`'s `supported`, or null when the
   *  browser lacks the API or can't answer. */
  decodes(config: MediaDecodingConfiguration): Promise<boolean | null>;
  /** Whether the screen shows high dynamic range. */
  hdrScreen: boolean;
}

/** Each video codec by its ffprobe name: the codec string tested at
 *  8 bits and, for a codec that has one, at 10. HEVC is tested as
 *  `hvc1`, the tag Parlour's remux gives it (T20). */
export const VIDEO_CODECS: Record<string, { eight: string; ten?: string }> = {
  h264: { eight: 'avc1.640028', ten: 'avc1.6E0028' },
  hevc: { eight: 'hvc1.1.6.L120.90', ten: 'hvc1.2.4.L120.90' },
  vp9: { eight: 'vp09.00.40.08', ten: 'vp09.02.40.10' },
  av1: { eight: 'av01.0.08M.08', ten: 'av01.0.08M.10' },
  vp8: { eight: 'vp8' },
};

/** Each sound codec by its ffprobe name, as its codec string in MP4. */
export const AUDIO_CODECS: Record<string, string> = {
  aac: 'mp4a.40.2',
  mp3: 'mp4a.6B',
  opus: 'opus',
  flac: 'flac',
  alac: 'alac',
  ac3: 'ac-3',
  eac3: 'ec-3',
  dts: 'dtsc',
  truehd: 'mlpa',
  vorbis: 'vorbis',
};

/** What a WebM file may carry. */
const WEBM_VIDEO = ['vp8', 'vp9', 'av1'];
const WEBM_AUDIO = ['opus', 'vorbis'];

/** The picture a file's video is tested at. */
const HD = { width: 1920, height: 1080, bitrate: 8_000_000, framerate: 24 };
/** The picture HDR is tested at. */
const UHD = { width: 3840, height: 2160, bitrate: 20_000_000, framerate: 24 };

/** Whether Parlour's HLS can carry this type to the browser: MSE's
 *  answer, as hls.js would get it. A browser without MSE (an iPhone
 *  before iOS 17.1) plays HLS itself, and `canPlayType` answers for
 *  it. */
function playsInHls(a: Answers, type: string): boolean {
  return a.mse(type) ?? a.canPlay(type) === 'probably';
}

/** Whether a file of this type plays as it is: MediaCapabilities'
 *  answer where the browser has one, else `canPlayType`'s
 *  "probably". */
async function playsAsFile(a: Answers, kind: 'video' | 'audio', type: string): Promise<boolean> {
  const config: MediaDecodingConfiguration =
    kind === 'video'
      ? { type: 'file', video: { contentType: type, ...HD } }
      : { type: 'file', audio: { contentType: type } };
  return (await a.decodes(config)) ?? a.canPlay(type) === 'probably';
}

/** The names in `names` that pass `test`, in their order. */
async function those(names: string[], test: (name: string) => Promise<boolean>): Promise<string[]> {
  const passed = await Promise.all(names.map(test));
  return names.filter((_, i) => passed[i]);
}

/** The HDR formats the browser shows as HDR. Only on an HDR screen, and
 *  tested with the first codec it decodes at 10 bits that carries HDR. */
async function hdrFormats(a: Answers, tenBit: string[]): Promise<string[]> {
  if (!a.hdrScreen) return [];
  const formats: string[] = [];
  const codec = ['hevc', 'av1', 'vp9'].find((c) => tenBit.includes(c));
  const ten = codec ? VIDEO_CODECS[codec].ten : undefined;
  if (ten) {
    const video = { contentType: `video/mp4; codecs="${ten}"`, ...UHD, colorGamut: 'rec2020' as const };
    const pq = { ...video, transferFunction: 'pq' as const, hdrMetadataType: 'smpteSt2086' as const };
    const hlg = { ...video, transferFunction: 'hlg' as const };
    if (await a.decodes({ type: 'media-source', video: pq })) formats.push('hdr10');
    if (await a.decodes({ type: 'media-source', video: hlg })) formats.push('hlg');
  }
  // Dolby Vision profile 5, tagged as an MP4 carries it (T29). Its base
  // layer is for Dolby Vision screens only, so a browser that plays it
  // does Dolby Vision's own processing; and it is the one profile the
  // server asks this claim for. Profiles 7 and 8 carry an HDR10, SDR or
  // HLG picture that plays without it.
  if (playsInHls(a, 'video/mp4; codecs="dvh1.05.06"')) formats.push('dolby_vision');
  return formats;
}

/** Test the browser: what it plays as a file, in Parlour's HLS, at
 *  10 bits and in HDR. */
export async function probe(a: Answers): Promise<CapsReport> {
  const video = Object.keys(VIDEO_CODECS);
  const audio = Object.keys(AUDIO_CODECS);
  const hls = {
    video: video.filter((c) => playsInHls(a, `video/mp4; codecs="${VIDEO_CODECS[c].eight}"`)),
    audio: audio.filter((c) => playsInHls(a, `audio/mp4; codecs="${AUDIO_CODECS[c]}"`)),
  };
  const tenBit = video.filter((c) => {
    const ten = VIDEO_CODECS[c].ten;
    return ten !== undefined && playsInHls(a, `video/mp4; codecs="${ten}"`);
  });
  const formats = [
    {
      container: 'mp4',
      video: await those(video, (c) =>
        playsAsFile(a, 'video', `video/mp4; codecs="${VIDEO_CODECS[c].eight}"`),
      ),
      audio: await those(audio, (c) => playsAsFile(a, 'audio', `audio/mp4; codecs="${AUDIO_CODECS[c]}"`)),
    },
    {
      container: 'webm',
      video: await those(WEBM_VIDEO, (c) =>
        playsAsFile(a, 'video', `video/webm; codecs="${VIDEO_CODECS[c].eight}"`),
      ),
      audio: await those(WEBM_AUDIO, (c) => playsAsFile(a, 'audio', `audio/webm; codecs="${c}"`)),
    },
  ];
  return {
    direct: formats.filter((f) => f.video.length > 0),
    ...(hls.video.includes('hevc') && await a.efficientHevc?.() ? { hardware_hevc: true } : {}),
    hls,
    ten_bit: tenBit,
    hdr: await hdrFormats(a, tenBit),
  };
}

/** This browser's answers. */
export function browserAnswers(): Answers {
  const video = document.createElement('video');
  const managed = (window as { ManagedMediaSource?: typeof MediaSource }).ManagedMediaSource;
  const source = window.MediaSource ?? managed;
  return {
    mse: (type) => (source ? source.isTypeSupported(type) : null),
    canPlay: (type) => video.canPlayType(type),
    efficientHevc: async () => {
      try {
        const result = await navigator.mediaCapabilities.decodingInfo({
          type: source ? 'media-source' : 'file',
          video: { ...HD, contentType: 'video/mp4; codecs="hvc1.1.6.L123.90"' },
        });
        return result.supported && result.smooth && result.powerEfficient;
      } catch {
        return false;
      }
    },
    decodes: async (config) => {
      if (!navigator.mediaCapabilities) return null;
      try {
        return (await navigator.mediaCapabilities.decodingInfo(config)).supported;
      } catch {
        return null;
      }
    },
    hdrScreen: window.matchMedia('(dynamic-range: high)').matches,
  };
}

/** How long the test may take before playback goes ahead without it. */
export const PROBE_TIMEOUT_MS = 2000;

let tested: Promise<CapsReport | null> | null = null;

/** This browser's report, tested once per page load. Null when it can't
 *  be made in time; the server then plans from its table for
 *  browsers. */
export function deviceCaps(): Promise<CapsReport | null> {
  tested ??= Promise.race([
    probe(browserAnswers()),
    new Promise<null>((resolve) => setTimeout(() => resolve(null), PROBE_TIMEOUT_MS)),
  ]).catch(() => null);
  return tested;
}
