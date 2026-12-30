// Shared API types (mirror the server DTOs).

import type { ListedTranscript } from './transcripts';
import type { Track } from './music';
import type { Trickplay } from './trickplay';

export interface User {
  id: string;
  username: string;
  is_admin: boolean;
}

export interface Profile {
  id: string;
  name: string;
  has_pin: boolean;
  avatar_color: string | null;
  initial: string;
  audio_lang: string | null;
  subtitle_lang: string | null;
  subtitle_mode: string;
  /** Home Screen rails in display order (UI7). */
  home_rails: HomeRail[];
  /** Inside an intro, recap or credits segment (SEG5, D22). */
  segment_skip: SegmentSkip;
  /** Next-episode countdown (SEG6). */
  autoplay_next: boolean;
}

export interface HomeRail {
  id: string;
  visible: boolean;
}

export interface Me {
  user: User;
  active_profile: Profile | null;
}

export interface Library {
  id: string;
  name: string;
  kind: string;
  created_at: string;
}

export interface LibraryDetail extends Library {
  paths: string[];
  /** Sidecar opt-in (D14, XFER5): may Parlour write next to the
   *  media? Off by default; set only by its own endpoint. */
  write_sidecars: boolean;
  /** Whether Parlour can write in each root folder right now. */
  folders: FolderAccess[];
}

export interface FolderAccess {
  path: string;
  writable: boolean;
  problem: string | null;
}

export interface RecommendationRow {
  kind: 'popular' | 'trending' | 'because' | 'top' | 'genres' | 'similar';
  seed: string | null;
  seed_id: string | null;
  items: Item[];
}

export interface Item {
  impression?: string;
  shared_genres?: string[];
  shared_people?: string[];
  id: string;
  library_id: string;
  parent_id: string | null;
  kind: string;
  title: string;
  sort_title: string;
  year: number | null;
  season_number: number | null;
  episode_number: number | null;
  /** The last episode, when the file holds several (D134). */
  episode_number_end: number | null;
  /** The day it aired, when its file gives that instead of a number (D157). */
  aired_on: string | null;
  overview: string | null;
  content_rating: string | null;
  genres: string[];
  vote_average: number | null;
  metadata_status: string;
  metadata_provider: string | null;
  has_poster: boolean;
  available: boolean;
  created_at: string;
  updated_at: string;
  /** In a library's or a season's list (D163): what this profile did with it. */
  user_state?: UserState | null;
  /** Series and seasons: the episodes left. */
  unwatched_episodes?: number | null;
  /** In a season's list, a playlist or a row of extras: the length, and a wide picture's path under `/api/v1/`. */
  duration_ms?: number | null;
  wide_artwork?: string | null;
  /** Extras: "Trailer", "Deleted scene" (D188). */
  what?: string;
}

export interface StreamInfo {
  stream_index: number;
  kind: string;
  codec: string | null;
  width: number | null;
  height: number | null;
  hdr_format: string | null;
  language: string | null;
  title: string | null;
  channels: number | null;
  is_default: boolean;
}

export interface SubtitleInfo {
  stream_index: number | null;
  source: string;
  format: string | null;
  language: string | null;
  title: string | null;
  is_forced: boolean;
  is_default: boolean;
  is_sdh: boolean;
}

export interface FileInfo {
  id: string;
  relative_path: string;
  size_bytes: number;
  container: string | null;
  duration_ms: number | null;
  /** Null for all but an admin. */
  probe_error: string | null;
  available: boolean;
  streams: StreamInfo[];
  subtitles: SubtitleInfo[];
}

export interface ImageInfo {
  kind: string;
  variant: string;
  /** Empty or `pending:` until the picture is stored. */
  path: string;
}

export interface CastMember {
  id: string;
  name: string;
  /** Their picture, as a path under `/api/v1/` (D186). */
  photo: string | null;
  character_name: string | null;
  sort_order: number;
}

/** Someone's page (D186): what they are in, newest first. */
export interface Person {
  id: string;
  name: string;
  photo: string | null;
  items: Item[];
}

/** A film and its sequels (D187), in the order they came out. */
export interface FilmCollection {
  /** TMDB's number. */
  id: number;
  name: string;
  picture: string | null;
  film_count: number;
  /** Not in a library's list of them. */
  items?: Item[];
}

/** One edition of a film; `name` is null for the plain one. */
export interface Edition {
  file_id: string;
  name: string | null;
  duration_ms: number | null;
  /** The one Play opens by itself. */
  selected: boolean;
}

export interface ItemDetail extends Item {
  /** Seasons and episodes: their show. Extras: their film or show. */
  series_id: string | null;
  series_title: string | null;
  children: Item[];
  /** Films and shows: the trailers first (D188). */
  extras: Item[];
  files: FileInfo[];
  /** What the viewer chooses between (D158); empty for one edition. */
  editions: Edition[];
  images: ImageInfo[];
  cast: CastMember[];
  /** Films: the collection it is in, with the others in it (D187). */
  collection: FilmCollection | null;
  similar: Item[];
  user_state: UserState | null;
}

/** Home rail rows that can be episodes (UI11): the series title,
 *  and which item's poster to show — the series' when it has one,
 *  else the item's own, null when neither has art. */
export interface RailItem extends Item {
  series_title?: string | null;
  poster_item_id?: string | null;
}

export interface ContinueItem extends RailItem {
  position_ms: number;
  duration_ms: number | null;
}

/** A tile in Home's library row (UI8). */
export interface LibraryTile {
  id: string;
  name: string;
  kind: string;
  item_count: number;
  /** Item whose backdrop the tile shows; null → a plain tile. */
  art_item_id: string | null;
}

/** One per-library Latest rail on Home (UI8). */
export interface LatestRail {
  library_id: string;
  library_name: string;
  library_kind: string;
  items: Item[];
}

export interface HomeData {
  continue_watching: ContinueItem[];
  recently_added: Item[];
  next_up: RailItem[];
  libraries: LibraryTile[];
  latest: LatestRail[];
}

export interface UserState {
  played: boolean;
  is_favorite: boolean;
  position_ms: number;
  play_count: number;
}

export interface SubtitleTrackInfo {
  id: string;
  language: string | null;
  title: string | null;
  is_forced: boolean;
  is_default: boolean;
  is_sdh: boolean;
  source: string;
  text: boolean;
  url: string | null;
  /** T5: a picture track inside the file; choosing it draws it into the
   *  video (`?subtitle=<id>`). */
  burnable: boolean;
}

export interface AudioStreamInfo {
  stream_index: number;
  codec: string | null;
  language: string | null;
  is_default: boolean;
}

/** One part of a film (D159), as playback-info takes it. */
export interface PartFile {
  file_id: string;
  index: number;
}

export interface PlaybackInfo {
  transcode_id: string | null;
  video_sentence: string | null;
  item_id: string;
  file_id: string;
  action: string;
  reason: string;
  stream_kind: string;
  stream_url: string;
  /** T23 (D60): `report` when the plan came from this browser's own
   *  report of what it plays, `table` when from the server's table for
   *  browsers (no report was sent). */
  decided_from: 'report' | 'table';
  /** The file's length as the scan measured it, or null. While a
   *  remux's playlist still grows (T20), the player takes this one, not
   *  the browser's measure of what is listed so far. */
  duration_ms: number | null;
  /** T24 (S-7, D65): the bandwidth, in kbps, this device last measured on
   *  this kind of network, or null. The player starts its estimate
   *  there. */
  last_bandwidth_kbps: number | null;
  resume_position_ms: number;
  played: boolean;
  /** D159: which part of the film this file is; null for a whole one.
   *  The length and resume point are the part's own. */
  part: { index: number; count: number } | null;
  /** The part to open when this one ends. */
  next_part: PartFile | null;
  subtitles: SubtitleTrackInfo[];
  default_subtitle_id: string | null;
  audio_streams: AudioStreamInfo[];
  /** SEG1: at most one per kind, start-ordered; manual wins over auto.
   *  Automatic rows below confidence 0.6 are never sent (D17), so a
   *  `heuristic` guess (stored at 0.5) does not appear here today. */
  segments: MediaSegment[];
  /** The active profile's choice for those segments (SEG5), read
   *  fresh with every playback. */
  segment_skip: SegmentSkip;
  /** The episode after this one in series order (SEG6, D23) — watched
   *  or not, skipping any with no available file — shaped like a Next
   *  Up row. Null for a movie and for the last episode. */
  next_episode: RailItem | null;
  /** Whether the active profile wants it played after the countdown
   *  card (SEG6, Preferences → Playback), read fresh with every
   *  playback. */
  autoplay_next: boolean;
  warnings: string[];
  /** T5: the picture subtitle drawn into this stream, if any. */
  burned_subtitle_id: string | null;
  /** T28: the file's scrub thumbnails, once made off peak; else null. */
  trickplay: Trickplay | null;
}

/** What the player does inside a segment (SEG5, D22): offer a Skip
 *  button, skip it automatically, or neither. */
export type SegmentSkip = 'button' | 'auto' | 'off';

export type SegmentKind = 'intro' | 'credits' | 'recap';
export type SegmentSource = 'chapters' | 'fingerprint' | 'manual' | 'heuristic';

export interface MediaSegment {
  kind: SegmentKind;
  start_ms: number;
  end_ms: number;
  source: SegmentSource;
  confidence: number;
}

/** The SEG4 editor's view of one item (`GET /api/v1/admin/items/{id}/segments`). */
export interface SegmentEditorView {
  item_id: string;
  /** The file playback serves — the times are into it. Null when the
   *  item has no playable file: nothing can be added then. */
  file: { id: string; relative_path: string; duration_ms: number | null } | null;
  /** Every stored row, kind by kind (recap, intro, credits), each
   *  kind's manual row first, then the detectors. */
  rows: StoredSegment[];
}

/** One stored `media_segments` row and what it means for playback now. */
export interface StoredSegment {
  kind: SegmentKind;
  source: SegmentSource;
  /** Both null on a manual "no segment of this kind here" marker (D21). */
  start_ms: number | null;
  end_ms: number | null;
  confidence: number;
  status: 'used' | 'no_segment' | 'overridden' | 'hidden' | 'below_floor' | 'outranked';
  updated_at: string;
}

export interface Job {
  id: string;
  kind: string;
  library_id: string | null;
  payload: unknown;
  status: string;
  progress_done: number;
  progress_total: number;
  errors: { path: string | null; message: string }[];
  result: Record<string, unknown> | null;
  created_at: string;
  started_at: string | null;
  finished_at: string | null;
}

export interface StreamPlan {
  action: string;
  reason: string;
  /** 'aac': AB10's audio fallback copy of a book track; 'live': LTV6's
   *  live channel, copied into Parlour's live HLS. */
  delivery: 'file' | 'hls' | 'aac' | 'live';
  client: string;
  network: string;
  /** T23 (D60): what a video's plan was made from: the client's own
   *  report, or the server's table for its kind. Null for a book or a
   *  live channel. */
  decided_from: 'report' | 'table' | null;
  container: string | null;
  bitrate_kbps: number | null;
  video: {
    codec: string | null;
    width: number | null;
    height: number | null;
    hdr_format: string | null;
    /** T23: whether the client shows that HDR as HDR, as its report
     *  says; null for SDR video or without a report. */
    hdr_shown: boolean | null;
    /** T29: when `hdr_shown` is false, what the client shows instead:
     *  `HDR10`, `HLG` or `SDR` (Dolby Vision plays as its base layer). */
    hdr_shown_as: string | null;
    mode: string;
  } | null;
  audio: {
    codec: string | null;
    language: string | null;
    channels: number | null;
    is_default: boolean;
    mode: string;
  } | null;
}

export interface PlaybackSession {
  session_id: string;
  username: string;
  profile_name: string;
  item_id: string;
  item_title: string;
  item_kind: string;
  series_title: string | null;
  season_number: number | null;
  episode_number: number | null;
  /** The last episode, when the file holds several (D134). */
  episode_number_end: number | null;
  /** The day it aired, when its file gives that instead of a number (D157). */
  aired_on: string | null;
  /** A song's album (D147). */
  album_id: string | null;
  poster_item_id: string | null;
  /** POD6: a podcast episode's show, and its cached artwork (LTV6: a
   *  live channel's cached logo). */
  podcast_id: string | null;
  artwork_url: string | null;
  /** LTV6: a live TV session's channel (also `item_id`) and its number. */
  channel_id: string | null;
  channel_number: string | null;
  /** A live session's library kind: `livetv`, or `radio` for a station
   *  (review/fix loop, LTV10 discrepancy 2). Null otherwise. */
  library_kind: string | null;
  started_at: string;
  last_seen: string;
  position_ms: number;
  duration_ms: number | null;
  client: {
    name: string | null;
    version: string | null;
    device: string | null;
    user_agent: string | null;
  };
  remote: { ip: string | null; forwarded_for: string | null; protocol: string | null };
  plan: StreamPlan | null;
  /** T27: a video transcode's backend (`nvenc`, `software`), and why it
   *  isn't the preferred one when it fell back. Null for other sessions. */
  transcode: {
    backend: string;
    fallback: string | null;
    behind: boolean;
    /** T8: the sizes it makes, smallest first, e.g. `540p`. */
    rungs: string[];
    /** T8: FFmpeg's latest speed (1 is real time), null between runs. */
    speed: number | null;
    /** T8: the FFmpeg command line, quoted for a shell; null between runs. */
    command: string | null;
  } | null;
}

export interface ActivityEntry {
  id: string;
  created_at: string;
  kind: string;
  user_id: string | null;
  profile_id: string | null;
  item_id: string | null;
  actor: string | null;
  summary: string;
  detail: Record<string, unknown>;
}

export interface ActivityPage {
  entries: ActivityEntry[];
  next_before: string | null;
}

export interface Notice {
  id: string;
  kind: string;
  severity: 'info' | 'warning' | 'error';
  summary: string;
  detail: Record<string, unknown>;
  created_at: string;
  updated_at: string;
}

export interface ServerInfo {
  name: string;
  version: string;
  port: number;
  db: 'ok' | 'unreachable';
  urls: { lan: string | null; tailnet: string | null; public: string | null };
  /** XFER7: nightly backups (`folder` null = off). D39: set on
   *  Server → Import/Export; `source` says whether an admin saved it
   *  or it is still the environment's default. */
  backups: {
    folder: string | null;
    keep: number;
    include_hashes: boolean;
    source: 'saved' | 'environment';
  };
  jobs: {
    queued: number;
    running: number;
    failed_recent: number;
    succeeded_recent: number;
  } | null;
  actions: { restart: boolean; shutdown: boolean };
}

export interface Candidate {
  provider: string;
  provider_id: number;
  title: string;
  year: number | null;
  overview: string | null;
  poster_url: string | null;
  confidence: number;
}

export interface ReviewItem {
  id: string;
  library_id: string;
  kind: string;
  title: string;
  year: number | null;
  candidates: Candidate[];
}

export interface AdminUser {
  id: string;
  username: string;
  is_admin: boolean;
  created_at: string;
  profile_count: number;
  /** D140: may have the server download podcast episodes for a phone. */
  podcast_downloads: boolean;
  /** D37: imported without a password; an admin must set one. */
  password_locked: boolean;
}

export interface Invite {
  id: string;
  created_at: string;
  expires_at: string;
  used_at: string | null;
  used_by: string | null;
}

/** `large`: for a cover at the head of a page or the system's player (D166). */
export function posterUrl(itemId: string, large = false): string {
  return artworkUrl(`items/${itemId}/artwork/poster?v=${large ? 'w780' : 'w300'}`);
}

let changed = 0;

/** A title got other pictures. A browser doesn't ask again for a picture
 *  this tab has shown, so from now on they all have another address. */
export function picturesChanged() {
  changed = Date.now();
}

/** Where a picture is that the server names by its path. */
export function artworkUrl(path: string): string {
  return `/api/v1/${path}${changed ? `${path.includes('?') ? '&' : '?'}at=${changed}` : ''}`;
}

/** "Watched" or "3 episodes left" (D163); null when there is nothing to say. */
export function watchedLabel(item: Item): string | null {
  if (item.user_state?.played) return 'Watched';
  const left = item.unwatched_episodes;
  return left ? `${left} ${left === 1 ? 'episode' : 'episodes'} left` : null;
}

/** A film's or show's backdrop, or an episode's still. */
export function wideUrl(item: ItemDetail, size = 'original'): string | null {
  const stored = item.images.filter((i) => i.path !== '' && !i.path.startsWith('pending:'));
  const kind = ['backdrop', 'still'].find((k) => stored.some((i) => i.kind === k));
  return kind ? artworkUrl(`items/${item.id}/artwork/${kind}?v=${size}`) : null;
}

/** XFER2: what opting into artwork would add to an export now
 *  (`GET /api/v1/admin/export/estimate`). */
export interface ExportEstimate {
  artwork_files: number;
  artwork_bytes: number;
  /** Cached images whose file is gone or can't be named; they
   *  travel as provider references only. */
  artwork_unavailable: number;
}

/** A manual export on the server's disk (`GET /api/v1/admin/export`). */
export interface StoredBundle {
  id: string;
  file_name: string;
  bytes: number;
  exported_at: string;
  hashes_included: boolean;
  artwork_included: boolean;
}

/** XFER8 / D39: the nightly backup setting (`GET /api/v1/admin/backup`). */
export interface BackupSettingsView {
  /** `saved` = set on Server → Import/Export; `environment` = nothing
   *  saved yet, so PARLOUR_BACKUP_DIR / _KEEP apply. */
  source: 'saved' | 'environment';
  /** null = nightly backups are off. */
  folder: string | null;
  keep: number;
  include_hashes: boolean;
  /** Why the folder can't take a bundle right now; null when it can. */
  folder_problem: string | null;
  updated_at: string | null;
  updated_by: string | null;
  environment: { folder: string | null; keep: number };
}

/** T21: one kind's share of the streaming cache. */
export interface CacheKindUsage {
  kind: 'remux' | 'audio' | 'subtitle' | 'segments' | 'trickplay';
  entries: number;
  bytes: number;
}

/** T21: what a sweep of the streaming cache found and did. */
export interface CacheSweep {
  at: string;
  /** What started it: start, timer, job, settings, admin or remux. */
  reason: string;
  /** The copies kept, their bytes, and each kind's share. */
  entries: number;
  bytes: number;
  kinds: CacheKindUsage[];
  /** Of those, copies of titles someone is partway through. */
  pinned_entries: number;
  pinned_bytes: number;
  in_use_entries: number;
  /** What it deleted: in all, for a row gone, and pinned ones. */
  evicted_entries: number;
  evicted_bytes: number;
  evicted_orphans: number;
  evicted_pinned: number;
  max_bytes: number;
  /** The copies kept fit the size. */
  size_met: boolean;
  /** The disk has its 10% free (true when it can't be measured). */
  floor_met: boolean;
}

/** T21 (D58): the streaming cache (`GET /api/v1/admin/cache`). */
export interface CacheView {
  /** The size in force, in GB (decimal, as `formatBytes` counts). */
  max_gb: number;
  default_gb: number;
  max_allowed_gb: number;
  /** `saved` = set on Server → Streaming; `default` = nothing saved. */
  source: 'saved' | 'default';
  updated_at: string | null;
  updated_by: string | null;
  floor_percent: number;
  /** The cache's disk now; null when it can't be measured. */
  disk: { free_bytes: number; total_bytes: number; floor_bytes: number } | null;
  /** The last sweep; null until one has run. */
  last_sweep: CacheSweep | null;
}

/** T1 (D67): one backend in the test of what can encode here. */
export interface TranscodeBackend {
  /** `software`; from Stage C also `nvenc`, `vaapi`, `qsv`. */
  kind: string;
  /** `works`: its test encode passed. `failed`: it didn't, or FFmpeg
   *  didn't run. `missing`: this FFmpeg lacks an encoder it needs, so
   *  it wasn't tried. */
  status: 'works' | 'failed' | 'missing';
  /** The encoders its test encode used, such as `libx264` and `aac`. */
  encoders: string[];
  /** How long a passing test encode took. */
  elapsed_ms: number | null;
  /** T26: the card and its driver, for a backend that has one. */
  device: string | null;
  /** T11: the pixels a second its timed encode converted: its budget.
   *  Null for NVENC (its budget is its sessions) and when not timed. */
  pixels_per_sec: number | null;
  /** Whether it makes HEVC too, for a device whose chip plays it (D191). */
  hevc: boolean;
  /** Why it failed or is missing. */
  error: string | null;
}

/** T1 (D67): one test of what can encode here. */
export interface TranscodeProbe {
  /** When it started. */
  at: string;
  /** What started it: `start` or `admin`. */
  reason: string;
  ffmpeg: {
    /** `PARLOUR_FFMPEG`, or `ffmpeg`. */
    command: string;
    version: string | null;
    /** The first thing FFmpeg couldn't answer. */
    error: string | null;
    /** Hardware video encoders FFmpeg lists; not tested before Stage C. */
    hw_encoders: string[];
    /** Hardware decoding methods FFmpeg lists. */
    hwaccels: string[];
  };
  backends: TranscodeBackend[];
}

/** T1 (D67): `GET /api/v1/admin/transcoding`, and the answer to
 *  `POST /api/v1/admin/transcoding/probe`. */
export interface TranscodingView {
  /** A test is running now. */
  probing: boolean;
  /** The last finished test; null until one has finished. */
  last: TranscodeProbe | null;
}

/** XFER8: one library's sidecar status (`GET /api/v1/admin/sidecars`),
 *  from the ledgers XFER4–XFER6 already keep. */
export interface LibrarySidecars {
  id: string;
  name: string;
  kind: string;
  supported: boolean;
  write_sidecars: boolean;
  folders: FolderAccess[];
  unwritable_notice: boolean;
  items: number;
  sidecars: number;
  sidecars_overridden: number;
  nfos_read: number;
  nfos_written: number;
  artwork_written: number;
}

/** XFER8: an uploaded bundle waiting for its dry run and apply. */
export interface PendingUpload {
  id: string;
  bytes: number;
  uploaded_at: string | null;
}

/** XFER3's import report (`import::Report`): the dry run's answer and
 *  the apply job's result. */
export interface ImportTally {
  created: number;
  updated: number;
  existing: number;
  skipped: number;
}

export interface ImportPath {
  path: string;
  exists_here: boolean;
}

export interface ImportReport {
  dry_run: boolean;
  manifest: {
    format: string;
    format_version: number;
    server_version: string;
    exported_at: string;
    hashes_included: boolean;
    artwork_included: boolean;
  };
  users: {
    username: string;
    is_admin: boolean;
    action: 'create' | 'existing' | 'adopt' | 'conflict';
    sign_in: 'from_bundle' | 'locked' | 'kept' | 'none';
    existing_username: string | null;
    note: string | null;
  }[];
  libraries: {
    name: string;
    kind: string;
    action: 'create' | 'existing' | 'conflict';
    bundle_paths: ImportPath[];
    paths_added: ImportPath[];
    note: string | null;
  }[];
  conflicts: { what: string; key: string; reason: string }[];
  conflicts_total: number;
  profiles: ImportTally;
  access: ImportTally;
  items: ImportTally;
  items_matched_by_provider_id: number;
  people: ImportTally;
  credits: ImportTally;
  segments: ImportTally;
  images: ImportTally;
  /** Format v2 (D40): books' matches. */
  book_matches: ImportTally;
  artwork_files: ImportTally;
  watch_state: ImportTally;
  /** Format v3 (D36a): audiobook progress, by library + stable_key.
   * Absent from a report a server older than D36(a) stored. */
  book_progress?: ImportTally;
  /** Format v3 (D36a): podcast-episode progress, by show feed URL + guid.
   * Absent from a report a server older than D36(a) stored. */
  episode_progress?: ImportTally;
  /** Format v6 (D54): payments to podcasts. Absent from an older report. */
  payments?: ImportTally;
  recent_searches: ImportTally;
  activity: ImportTally;
  notes: string[];
}

/** An import job's result is the report; anything else isn't. */
export function asImportReport(value: unknown): ImportReport | null {
  const r = value as Partial<ImportReport> | null;
  return r && typeof r === 'object' && r.manifest && Array.isArray(r.users)
    ? (r as ImportReport)
    : null;
}

export function formatBytes(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)} GB`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)} MB`;
  return `${(n / 1e3).toFixed(0)} KB`;
}

/** "2", or "1–2" for a file that holds several episodes (D134). */
export function episodeNumbers(first: number, last?: number | null): string {
  return last ? `${first}–${last}` : `${first}`;
}

/** "S1:E2 · Pilot" — the episode line on posters and the Now
 *  Playing card. Null when neither number nor title is known. */
export function episodeLabel(
  season: number | null,
  episode: number | null,
  title: string | null,
  lastEpisode?: number | null,
  airedOn?: string | null,
): string | null {
  const where = airedOn
    ? airedDate(airedOn)
    : season !== null && episode !== null ? `S${season}:E${episodeNumbers(episode, lastEpisode)}` : null;
  // Without a title of its own, a dated episode is called by its date.
  return [where, title === where ? null : title].filter(Boolean).join(' · ') || null;
}

/** "5 Mar 2024", from "2024-03-05". The server titles episodes the same way. */
export function airedDate(day: string): string {
  const [year, month, date] = day.split('-').map(Number);
  const names = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
  return `${date} ${names[month - 1]} ${year}`;
}

/** One timestamp style everywhere on the admin pages:
 *  "Nov 15, 2026, 3:55 AM" in the viewer's locale. */
export function formatDateTime(iso: string): string {
  return new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
}

/** Readable names for job kinds (Dashboard + Server → Jobs). */
export const JOB_KIND_LABELS: Record<string, string> = {
  scan_library: 'Library scan',
  fetch_metadata: 'Metadata match',
  download_artwork: 'Artwork download',
  import_emby: 'Emby import',
  purge_activity: 'Activity clean-up',
  detect_segments: 'Segment detection',
  export_bundle: 'Server export',
  import_bundle: 'Server import',
  refresh_podcasts: 'Podcast check and download',
  fetch_transcripts: 'Podcast transcripts',
  measure_loudness: 'Song loudness',
  refresh_livetv: 'Live TV refresh',
  refresh_livetv_guide: 'Live TV guide refresh',
  pretranscode: 'Off-peak video conversion',
  trickplay: 'Scrub thumbnails',
};

export function jobKindLabel(kind: string): string {
  return JOB_KIND_LABELS[kind] ?? kind;
}

/** XFER7: a nightly backup is an `export_bundle` job whose payload
 *  says `trigger: "nightly"`; its bundle lives in the backup folder. */
export function isNightlyBackup(job: Job): boolean {
  const payload = job.payload as { trigger?: unknown } | null;
  return job.kind === 'export_bundle' && payload?.trigger === 'nightly';
}

/** A job's name in lists: the kind's label, or "Nightly backup". */
export function jobLabel(job: Job): string {
  return isNightlyBackup(job) ? 'Nightly backup' : jobKindLabel(job.kind);
}

/** Container names as people know them. The server stores
 *  ffprobe's first format name, which is the family, not the
 *  file type: `mov` covers both MP4 and MOV files. */
const CONTAINER_LABELS: Record<string, string> = {
  matroska: 'MKV',
  mov: 'MP4/MOV',
  mpegts: 'TS',
  hls: 'HLS',
  avi: 'AVI',
  webm: 'WebM',
};

export function containerLabel(name: string | null): string {
  if (!name) return 'Unknown';
  return CONTAINER_LABELS[name.toLowerCase()] ?? name.toUpperCase();
}

export function formatDurationMs(ms: number | null): string {
  if (!ms) return '';
  const totalSec = Math.floor(ms / 1000);
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  return h > 0
    ? `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
    : `${m}:${String(s).padStart(2, '0')}`;
}

/** A short "Browser on OS" label for the Now Playing card. Display
 *  only — the server never derives capabilities from it. */
export function deviceLabel(ua: string): string {
  const browser = /Silk\//.test(ua)
    ? 'Silk'
    : /Edg\//.test(ua)
      ? 'Edge'
      : /Firefox\//.test(ua)
        ? 'Firefox'
        : /Chrome\//.test(ua)
          ? 'Chrome'
          : /Safari\//.test(ua)
            ? 'Safari'
            : 'Browser';
  const os = /Android/.test(ua)
    ? 'Android'
    : /iPhone|iPad|iPod/.test(ua)
      ? 'iOS'
      : /Windows/.test(ua)
        ? 'Windows'
        : /Mac OS X/.test(ua)
          ? 'macOS'
          : /Linux/.test(ua)
            ? 'Linux'
            : '';
  return os ? `${browser} on ${os}` : browser;
}

// ------------------------------------------------------------ audiobooks
// Phase 10 (AB3/AB4): `/api/v1/audiobooks`. Positions are
// book-global milliseconds from the start of track 0.

export interface BookProgress {
  position_ms: number;
  duration_ms: number | null;
  finished: boolean;
  finished_at: string | null;
  last_listened_at: string | null;
  updated_at: string | null;
  /** AB11: hidden from Continue Listening until the position next moves. */
  hidden: boolean;
  /** AB11: when the last writer says it made the update (its own clock). */
  client_updated_at: string | null;
}

export interface Book {
  id: string;
  library_id: string;
  title: string;
  sort_title: string;
  year: number | null;
  overview: string | null;
  genres: string[];
  authors: string[];
  narrators: string[];
  duration_ms: number;
  track_count: number;
  chapter_count: number;
  has_cover: boolean;
  available: boolean;
  created_at: string;
  progress: BookProgress;
  // AB6: the book-only fields, merged from the book's sources and any
  // match, and the match on record.
  subtitle: string | null;
  publisher: string | null;
  isbn: string | null;
  asin: string | null;
  language: string | null;
  google_books_id: string | null;
  open_library_id: string | null;
  match: BookMatch | null;
  // AB7: authors with their author-page ids (same order as
  // `authors`), and the series the book sits in, in its own order.
  author_refs: AuthorRef[];
  series: BookSeriesRef[];
}

/** AB7: an author of a book, and the id of their page. */
export interface AuthorRef {
  id: string;
  name: string;
}

/** AB7 (D28): a series a book sits in, and its place there. */
export interface BookSeriesRef {
  id: string;
  name: string;
  sequence: string | null;
}

/** AB7: one series, as the series list gives it. */
export interface Series {
  id: string;
  library_id: string;
  name: string;
  sort_name: string;
  book_count: number;
  finished_count: number;
  cover_book_id: string | null;
}

/** AB7: a series page — its books in sequence order. */
export interface SeriesDetail extends Series {
  books: Book[];
}

/** AB7: one author, as the authors list gives it. */
export interface Author {
  id: string;
  name: string;
  book_count: number;
}

/** AB7: a series one author's books sit in. */
export interface AuthorSeries {
  id: string;
  library_id: string;
  name: string;
  book_count: number;
}

/** AB7: an author page — their books by title, and their series. */
export interface AuthorDetail extends Author {
  books: Book[];
  series: AuthorSeries[];
}

/** AB7: a book's sequence in one series, as a label ("Book 2"). */
export function sequenceLabel(book: Book, seriesId: string): string | null {
  const seq = book.series.find((s) => s.id === seriesId)?.sequence;
  return seq ? `Book ${seq}` : null;
}

/** AB6: what an admin's match left on a book. */
export interface BookMatch {
  provider: string;
  provider_id: string;
  mode: MatchMode;
  matched_at: string;
}

/** AB6 (D30): how a match lays a provider's values over a book. */
export type MatchMode = 'overwrite' | 'fill_gaps';

/** AB6: the book providers, in D30's order (Google Books is the
 *  default). Audnexus is deliberately absent (its terms). */
export const BOOK_PROVIDERS: { id: string; label: string }[] = [
  { id: 'google', label: 'Google Books' },
  { id: 'openlibrary', label: 'Open Library' },
];

/** AB6: one provider search result. */
export interface BookCandidate {
  provider: string;
  provider_id: string;
  title: string;
  subtitle: string | null;
  authors: string[];
  narrators: string[];
  publisher: string | null;
  year: number | null;
  description: string | null;
  genres: string[];
  isbn: string | null;
  asin: string | null;
  language: string | null;
  cover_url: string | null;
  confidence: number;
}

export interface BookSearchResult {
  provider: string;
  title: string;
  author: string | null;
  results: BookCandidate[];
}

/** AB6: what applying a match did. */
export interface BookMatchReport {
  provider: string;
  provider_id: string;
  mode: MatchMode;
  changed: boolean;
  cover: 'applied' | 'kept' | 'none' | 'failed';
  sidecar_written: boolean;
  cover_written: boolean;
  left_alone: string[];
  errors: string[];
}

/** AB6: an audiobooks library's metadata precedence. */
export interface MetadataPrecedence {
  library_id: string;
  sources: string[];
  default: string[];
  available: string[];
}

/** AB11: an audiobooks library's own settings (Audiobookshelf's). */
export interface AudiobookSettingsValues {
  parse_subtitles: boolean;
  finish_remaining_seconds: number;
  finish_percent: number | null;
}

/** POD5: a podcasts library's finish rule for episodes (AB11's twin). */
export interface PodcastSettingsValues {
  finish_remaining_seconds: number;
  finish_percent: number | null;
}

export interface PodcastSettings extends PodcastSettingsValues {
  library_id: string;
  default: PodcastSettingsValues;
}

/** D41 (POD5): a profile as Server → Users lists it, with the
 *  permissions only an admin sets. */
/** One library grant, for Server → Users (review M11). */
export interface LibraryGrant {
  library_id: string;
  library_name: string;
  profile_id: string;
  profile_name: string;
  username: string;
  max_rating: string | null;
}

export interface AdminProfile {
  id: string;
  user_id: string;
  username: string;
  name: string;
  /** May this profile see shows whose feed marks them explicit? */
  allow_explicit: boolean;
}

export interface AudiobookSettings extends AudiobookSettingsValues {
  library_id: string;
  default: AudiobookSettingsValues;
}

/** AB6: what each metadata source is, for the precedence editor. */
export const METADATA_SOURCES: Record<string, string> = {
  folder: 'Folder names (title, author folder)',
  tags: "Audio tags (the first track's)",
  nfo: '.nfo file (Audiobookshelf-style "Key: value")',
  txt: 'desc.txt and reader.txt',
  opf: '.opf file',
  abs_json: "Audiobookshelf's metadata.json",
  sidecar: "Parlour's book.parlour.json, or a match",
};

export interface BookTrack {
  index: number;
  file_id: string;
  title: string;
  start_ms: number;
  duration_ms: number | null;
  container: string | null;
  codec: string | null;
  content_type: string;
  size_bytes: number;
  stream_url: string;
  /** AB10: the decision for the profile the page named (`?client=web`);
   *  null when it named none. */
  plan: BookTrackPlan | null;
}

/** AB10: one track's stream decision. Anything but DirectPlay means
 *  `stream_url` is the AAC fallback, which answers 503 + Retry-After
 *  until the server has made it. */
export interface BookTrackPlan {
  action: 'DirectPlay' | 'Remux' | 'Transcode';
  reason: 'Direct' | 'ContainerUnsupported' | 'CodecUnsupported';
  mode: 'direct_play' | 'copy' | 'transcode';
  delivery: 'file' | 'aac';
  client: string;
}

/** AB10: does this track play through the AAC fallback? */
export function usesFallback(t: BookTrack): boolean {
  return !!t.plan && t.plan.action !== 'DirectPlay';
}

export interface BookChapter {
  index: number;
  title: string;
  start_ms: number;
  end_ms: number;
}

export interface BookDetail extends Book {
  tracks: BookTrack[];
  chapters: BookChapter[];
}

/** Where an item opens: books have their own page. */
export function itemHref(item: { id: string; kind: string }): string {
  return item.kind === 'audiobook' ? `/book/${item.id}` : `/item/${item.id}`;
}

/** Which track holds a book-global position, and how far into it:
 *  the last track starting at or before it (positions past the end
 *  land at the end of the last track). */
export function locateInBook(
  tracks: BookTrack[],
  positionMs: number,
): { track: number; offsetMs: number } {
  if (tracks.length === 0) return { track: 0, offsetMs: 0 };
  let i = 0;
  while (i + 1 < tracks.length && tracks[i + 1].start_ms <= positionMs) i++;
  const len = tracks[i].duration_ms ?? Infinity;
  return { track: i, offsetMs: Math.max(0, Math.min(positionMs - tracks[i].start_ms, len)) };
}

/** The chapter playing at a book-global position, or -1. */
export function chapterAt(chapters: BookChapter[], positionMs: number): number {
  let found = -1;
  for (let i = 0; i < chapters.length; i++) {
    if (chapters[i].start_ms <= positionMs) found = i;
    else break;
  }
  return found;
}

// ------------------------------------------------------------ listening
// AB8 (D29/D35): listening sessions, their stats, and the audiobook
// Home shelves.

/** One listening session (`/api/v1/listening/sessions`, and the admin
 *  list at `/api/v1/admin/listening/sessions`). */
export interface ListeningSession {
  id: string;
  profile_id: string;
  username: string;
  profile_name: string;
  /** The book; null for a podcast episode's session (POD5). */
  item_id: string | null;
  /** POD5: the episode and its show, for an episode's session. */
  episode_id: string | null;
  podcast_id: string | null;
  show_title: string | null;
  /** POD6: an episode's show artwork (Parlour's cache), else null. */
  artwork_url: string | null;
  title: string;
  has_cover: boolean;
  authors: string[];
  started_at: string;
  last_seen_at: string;
  ended_at: string | null;
  /** 'stopped' | 'replaced' | 'timeout' | 'admin'; null while open. */
  end_reason: string | null;
  start_position_ms: number;
  position_ms: number;
  duration_ms: number | null;
  /** Time actually spent listening (pauses excluded). */
  listened_ms: number;
  client_name: string | null;
  client_version: string | null;
  device_name: string | null;
  /** Open and still reporting: the player is on it now. */
  live: boolean;
}

export interface ListeningSessionPage {
  sessions: ListeningSession[];
  next_before: string | null;
}

/** T24 (D65): one finished video playback and what it measured, from
 *  GET /api/v1/admin/playback/quality (Server → Sessions). */
export interface PlaybackQuality {
  session_id: string;
  profile_id: string;
  username: string;
  profile_name: string;
  item_id: string;
  /** The title, or for an episode "Show S1:E2 · Episode title". */
  title: string;
  client_name: string | null;
  device_name: string | null;
  /** The server's call from the address (T19). */
  network: 'lan' | 'tailnet' | 'public';
  /** `file` or `hls`, and the engine's action; null without a plan. */
  delivery: string | null;
  action: string | null;
  started_at: string;
  ended_at: string;
  played_ms: number;
  startup_ms: number | null;
  rebuffer_count: number;
  rebuffer_ms: number;
  switch_count: number;
  dropped_frames: number | null;
  total_frames: number | null;
  avg_bitrate_kbps: number | null;
  bandwidth_kbps: number | null;
  recoveries: number;
  error: string | null;
}

export interface PlaybackQualityPage {
  sessions: PlaybackQuality[];
  next_before: string | null;
  /** R6: the cursor's second half, sent back as `before_session`. */
  next_before_session: string | null;
}

export interface ListeningStats {
  time_zone: string;
  total_ms: number;
  sessions: number;
  days_listened: number;
  today_ms: number;
  /** Days with listening, newest first (`YYYY-MM-DD`). */
  days: { date: string; listened_ms: number }[];
  /** Books by listening time, most first. */
  books: {
    item_id: string;
    title: string;
    has_cover: boolean;
    listened_ms: number;
    sessions: number;
    last_listened_at: string;
  }[];
  /** POD6: shows by listening time, most first. */
  shows: {
    podcast_id: string;
    title: string;
    artwork_url: string | null;
    listened_ms: number;
    sessions: number;
    episodes: number;
    last_listened_at: string;
  }[];
}

/** `GET /api/v1/audiobooks/home`: Audiobookshelf's book shelves. */
export interface AudioShelves {
  continue_listening: Book[];
  continue_series: { series_id: string; series_name: string; book: Book }[];
  recently_added: Book[];
  recent_series: Series[];
  discover: Book[];
  listen_again: Book[];
  newest_authors: Author[];
}

/** The Home Screen rail ids of the book shelves, in default order. */
export const AUDIO_RAILS = [
  'continue_listening',
  'continue_series',
  'recently_added_books',
  'recent_series',
  'discover_books',
  'listen_again',
  'newest_authors',
] as const;
export type AudioRail = (typeof AUDIO_RAILS)[number];

export function isAudioRail(id: string): id is AudioRail {
  return (AUDIO_RAILS as readonly string[]).includes(id);
}

/** How long something is, in the apps' words (D168): "1 h 42 min"; '' when nobody knows. */
export function formatLength(ms: number | null | undefined): string {
  return ms ? formatListened(ms) : '';
}

/** "18 min", "2 h 5 min", "45 s" — a listening time. */
export function formatListened(ms: number): string {
  const secs = Math.floor(Math.max(0, ms) / 1000);
  if (secs < 60) return `${secs} s`;
  const mins = Math.round(secs / 60);
  const h = Math.floor(mins / 60);
  const m = mins % 60;
  if (h === 0) return `${m} min`;
  return m === 0 ? `${h} h` : `${h} h ${m} min`;
}

// ---------------------------------------------------------------- POD4

/** D32's four per-show settings (ABS's defaults: off, hourly, 0, 3). */
export interface ShowSettings {
  auto_download: boolean;
  /** Five-field cron, read in UTC. */
  check_schedule: string;
  /** 0 = keep all. */
  max_episodes_to_keep: number;
  /** 0 = no cap. */
  max_new_episodes_per_check: number;
}

/** A show in Server → Podcasts' list. */
export interface PodcastSummary {
  id: string;
  title: string;
  author: string | null;
  episodes: number;
  downloaded: number;
  last_checked_at: string | null;
  last_error: string | null;
  consecutive_failures: number;
  auto_download: boolean;
  check_schedule: string;
}

export interface PodcastEpisodeRow {
  id: string;
  title: string;
  published_at: string | null;
  duration_ms: number | null;
  season: number | null;
  episode_number: number | null;
  episode_type: string | null;
  enclosure_length: number | null;
  downloaded_at: string | null;
  file_size_bytes: number | null;
  file_duration_ms: number | null;
  download_queued: boolean;
}

/** A show's management page (admins only). */
export interface PodcastShow {
  id: string;
  library_id: string;
  library_name: string;
  title: string;
  sort_title: string;
  author: string | null;
  language: string | null;
  explicit: boolean;
  podcast_type: string | null;
  genres: string[];
  /** POD7: Apple's id, when the show was added from a directory search. */
  itunes_id: number | null;
  /** May hold a private token: shown to admins only. */
  feed_url: string;
  folder_path: string | null;
  last_checked_at: string | null;
  last_error: string | null;
  consecutive_failures: number;
  settings: ShowSettings;
  default: ShowSettings;
  refresh_queued: boolean;
  created_at: string;
  episodes: PodcastEpisodeRow[];
}

/** POD7: one show Apple's podcast directory found (admins only). */
export interface DirectoryResult {
  /** Apple's id for the show (`collectionId`). */
  itunes_id: number;
  title: string;
  author: string | null;
  /** null: Apple lists no feed address, so it can't be added. */
  feed_url: string | null;
  /** Apple's artwork, on Apple's CDN only; null for an initial tile. */
  artwork_url: string | null;
  genres: string[];
  episode_count: number | null;
  explicit: boolean;
  latest_episode_at: string | null;
  /** The show it already is in this library, or null. */
  added: { podcast_id: string; title: string } | null;
}

/** `POST /api/v1/admin/libraries/{id}/podcasts/search`. */
export interface DirectorySearch {
  country: string;
  results: DirectoryResult[];
}

export interface OpmlImportLine {
  name: string;
  outcome: 'added' | 'already_in_library' | 'repeated_in_file' | 'refused';
  podcast_id: string | null;
  error: string | null;
  new_episodes: number | null;
}

export interface OpmlImportReport {
  feeds: number;
  added: number;
  skipped: number;
  refused: number;
  lines: OpmlImportLine[];
}

export const OPML_OUTCOME_LABELS: Record<OpmlImportLine['outcome'], string> = {
  added: 'Added',
  already_in_library: 'Already in this library',
  repeated_in_file: 'Listed twice in the file',
  refused: 'Not added',
};

/** Where a notice can be dealt with, when it has such a place. */
export function noticeLink(n: Notice): { href: string; label: string } | null {
  switch (n.kind) {
    case 'job_failed':
      return { href: '/admin/jobs', label: 'Open jobs' };
    case 'metadata_review':
      return { href: '/admin/metadata', label: 'Review matches' };
    case 'sidecars_unwritable':
      return { href: '/admin/library', label: 'Open libraries' };
    case 'livetv_guide_failing': {
      const lib = n.detail?.library_id;
      return typeof lib === 'string' && lib
        ? { href: `/admin/livetv/guide?library=${encodeURIComponent(lib)}`, label: 'Open the guide' }
        : { href: '/admin/livetv/guide', label: 'Open the guide' };
    }
    case 'livetv_source_failing': {
      const id = n.detail?.source_id;
      return typeof id === 'string' && id
        ? { href: `/admin/livetv/sources/${encodeURIComponent(id)}`, label: 'Open the source' }
        : { href: '/admin/livetv', label: 'Open Live TV' };
    }
    case 'podcast_feed_failing': {
      const id = n.detail?.podcast_id;
      return typeof id === 'string' && id
        ? { href: `/admin/podcasts/${encodeURIComponent(id)}`, label: 'Open the show' }
        : { href: '/admin/podcasts', label: 'Open podcasts' };
    }
    default:
      return null;
  }
}

// ------------------------------------------------------- podcast pages
// POD6: the listener's side of podcasts (POD5's API, D31/D32/D41).

/** A show as a listener reaches it (`GET /api/v1/podcasts`). */
/** Where a listener can support a show (P2.0-1): https only (D52). */
export interface FundingLink {
  url: string;
  text: string | null;
}

export interface ListenerShow {
  id: string;
  library_id: string;
  title: string;
  sort_title: string;
  author: string | null;
  /** The feed's own description: HTML, shown through `feedHtml`. */
  description: string | null;
  language: string | null;
  explicit: boolean;
  podcast_type: string | null;
  genres: string[];
  created_at: string;
  last_checked_at: string | null;
  episode_count: number;
  downloaded_count: number;
  latest_published_at: string | null;
  finished_count: number;
  in_progress_count: number;
  /** Parlour's cached copy of the show's artwork; null → initial tile. */
  artwork_url: string | null;
  funding: FundingLink[];
}

/** Somebody the feed names; `role` is lower case, as "host, editor". */
export interface Credit {
  name: string;
  role: string;
}

/** AB10's decision for a downloaded episode (`?client=web`). */
export interface EpisodePlan {
  action: 'DirectPlay' | 'Remux' | 'Transcode';
  reason: 'Direct' | 'ContainerUnsupported' | 'CodecUnsupported';
  mode: 'direct_play' | 'copy' | 'transcode';
  delivery: 'file' | 'aac';
  client: string;
}

/** One episode as a listener sees it. */
export interface ListenerEpisode {
  id: string;
  podcast_id: string;
  library_id: string;
  show_title: string;
  artwork_url: string | null;
  title: string;
  subtitle: string | null;
  /** The feed's HTML, shown through `feedHtml`. */
  description: string | null;
  published_at: string | null;
  season: number | null;
  episode_number: number | null;
  episode_type: string | null;
  duration_ms: number | null;
  /** The length progress uses: the download's, else the feed's. */
  length_ms: number | null;
  downloaded: boolean;
  downloaded_at: string | null;
  size_bytes: number | null;
  file_duration_ms: number | null;
  container: string | null;
  codec: string | null;
  stream_url: string;
  /** `enclosure`: not downloaded; the stream redirects to the publisher. */
  delivery: 'file' | 'aac' | 'enclosure';
  content_type: string | null;
  plan: EpisodePlan | null;
  progress: BookProgress;
  /** On `GET /api/v1/podcast-episodes/{id}` only (P2.0-1). */
  transcripts?: ListedTranscript[];
  /** The show's; also on that answer only. */
  funding?: FundingLink[];
  /** Also there only: who is in it, else who makes the show. */
  people?: Credit[];
}

export interface ListenerShowDetail extends ListenerShow {
  people: Credit[];
  episodes: ListenerEpisode[];
}

/** `GET /api/v1/podcast-episodes/{id}/chapters` (read server-side). */
export interface EpisodeChapters {
  /** `file` (the download's marks), `feed` (the feed's list), or none. */
  source: 'file' | 'feed' | null;
  chapters: { start_ms: number; title: string }[];
  error: string | null;
}

/** A listener's state for one episode: finished, part-played, or new
 *  (never moved off the start, or put back there). */
export type EpisodeState = 'finished' | 'in_progress' | 'new';

export function episodeState(p: BookProgress): EpisodeState {
  if (p.finished) return 'finished';
  if (p.position_ms > 0) return 'in_progress';
  return 'new';
}

/** How far through an episode this profile is, 0–1 (for the ring). */
export function episodeFraction(e: ListenerEpisode): number {
  if (e.progress.finished) return 1;
  const len = e.length_ms ?? e.progress.duration_ms ?? 0;
  if (len <= 0) return e.progress.position_ms > 0 ? 0.05 : 0;
  return Math.max(0, Math.min(1, e.progress.position_ms / len));
}

/** "S2 · E5 · Bonus" — where an episode sits, when the feed says. */
export function episodeMarks(e: {
  season: number | null;
  episode_number: number | null;
  episode_type: string | null;
}): string {
  const parts: string[] = [];
  if (e.season !== null) parts.push(`S${e.season}`);
  if (e.episode_number !== null) parts.push(`E${e.episode_number}`);
  if (e.episode_type === 'trailer') parts.push('Trailer');
  if (e.episode_type === 'bonus') parts.push('Bonus');
  return parts.join(' · ');
}

/** A published date as a short local date ("27 Nov 2026"). */
export function formatDate(iso: string | null): string {
  if (!iso) return '';
  const at = new Date(iso);
  return airedDate(`${at.getFullYear()}-${at.getMonth() + 1}-${at.getDate()}`);
}

/** The chapter playing at a position, or -1. */
export function chapterIndexAt(chapters: { start_ms: number }[], positionMs: number): number {
  let found = -1;
  for (let i = 0; i < chapters.length; i++) {
    if (chapters[i].start_ms <= positionMs) found = i;
    else break;
  }
  return found;
}

// ---------------------------------------------------------------- POD8

export type PlaylistKind = 'audiobooks' | 'podcasts' | 'music' | 'videos';

/** What a playlist of each kind holds, one and many of them. */
export const PLAYLIST_HOLDS: Record<PlaylistKind, { one: string; many: string; a: string }> = {
  audiobooks: { one: 'book', many: 'books', a: 'a book' },
  podcasts: { one: 'episode', many: 'episodes', a: 'an episode' },
  music: { one: 'song', many: 'songs', a: 'a song' },
  videos: { one: 'title', many: 'titles', a: 'a film or an episode' },
};

/** POD8 (D35): one of this profile's playlists, as `GET /api/v1/playlists` lists it. */
export interface PlaylistSummary {
  id: string;
  /** Null for one of films and episodes: every library of those lists it (D189). */
  library_id: string | null;
  library_name: string | null;
  /** `audiobooks` (a playlist of books), `podcasts` (of episodes), `music` (of songs) or `videos`. */
  library_kind: PlaylistKind;
  name: string;
  description: string | null;
  created_at: string;
  updated_at: string;
  /** Entries this profile can reach (D41's hidden ones aren't counted). */
  item_count: number;
  duration_ms: number;
  /** With `?item_id=` / `?episode_id=`: whether it already holds that. */
  contains: boolean;
  /** Up to four cover addresses (Parlour's own). */
  covers: string[];
}

/** One entry of a playlist: a book, a podcast's episode, a song, or a film or a show's episode. */
export interface PlaylistEntry {
  /** The entry's own id: what reorder and remove name. */
  id: string;
  kind: 'book' | 'episode' | 'track' | 'video';
  added_at: string;
  book?: Book;
  episode?: ListenerEpisode;
  track?: Track;
  video?: RailItem;
}

/** A plan as part of the playlist it plays from (D189): the title after it there
 *  follows, a film too, and also for a profile that has autoplay off. */
export function inPlaylist(plan: PlaybackInfo, list: PlaylistEntry[]): PlaybackInfo {
  const at = list.findIndex((e) => e.video?.id === plan.item_id);
  if (plan.next_part || at < 0) return plan;
  return { ...plan, next_episode: list[at + 1]?.video ?? null, autoplay_next: true };
}

export interface PlaylistDetail extends PlaylistSummary {
  items: PlaylistEntry[];
}

/** POD8 (D35): a library's shared collection of books. */
export interface CollectionSummary {
  id: string;
  library_id: string;
  library_name: string;
  name: string;
  description: string | null;
  created_at: string;
  updated_at: string;
  book_count: number;
  /** With `?item_id=`: whether the book is in it. */
  contains: boolean;
  covers: string[];
}

export interface CollectionDetail extends CollectionSummary {
  books: Book[];
}

/** POD8 (D35): a bookmark in a book — a book-global time and a title. */
export interface Bookmark {
  id: string;
  item_id: string;
  position_ms: number;
  /** May be empty: the player shows the time instead. */
  title: string;
  created_at: string;
  updated_at: string;
}

// ------------------------------------------------------- live tv admin
// LTV4: Server → Live TV (channel management). A source's address is
// never sent back: only its host, and whether it holds credentials.

export type SelectionMode = 'all' | 'chosen';

/** LTV8: an M3U playlist, or an HDHomeRun tuner added by address. */
export type LiveTvSourceKind = 'm3u' | 'hdhomerun' | 'stations';

/** A source (`GET /api/v1/admin/livetv/libraries/{id}/sources`). */
export interface LiveTvSource {
  id: string;
  library_id: string;
  kind: LiveTvSourceKind;
  name: string;
  host: string | null;
  credentials: boolean;
  user_agent: string | null;
  max_streams: number;
  selection_mode: SelectionMode;
  refresh_schedule: string;
  last_checked_at: string | null;
  last_error: string | null;
  consecutive_failures: number;
  schedule_stopped: boolean;
  next_refresh_at: string | null;
  /** LTV8: a tuner's DeviceID; null for a playlist. */
  device_id: string | null;
  streams: number;
  available_streams: number;
  /** LTV8: available streams the tuner tags `drm` (unplayable). */
  drm_streams: number;
  carried_streams: number;
  channels: number;
  created_at: string;
}

/** A stream a source lists (never its URL). */
export interface LiveTvStream {
  id: string;
  name: string;
  group: string | null;
  tvg_id: string | null;
  tvg_chno: string | null;
  has_logo: boolean;
  available: boolean;
  /** LTV8: copy-protected on its tuner; listed, never playable or ticked. */
  drm: boolean;
  /** LTV8: the tuner's owner marked it a favourite. */
  favorite: boolean;
  position: number;
  created_at: string;
  last_seen_at: string;
  /** The channels it is on; none = not carried. */
  channel_ids: string[];
}

export interface LiveTvGroup {
  group: string | null;
  streams: number;
  carried: number;
}

export interface LiveTvSourceDetail {
  source: LiveTvSource;
  streams: LiveTvStream[];
  groups: LiveTvGroup[];
}

export type FilterAction = 'include' | 'exclude';
export type FilterField = 'group' | 'name' | 'url';

export interface LiveTvFilter {
  action: FilterAction;
  field: FilterField;
  pattern: string;
}

export type LiveTvNumbering =
  | { mode: 'provider' }
  | { mode: 'next_free'; from: number }
  | { mode: 'none' };

export interface SelectionReport {
  matched: string[];
  ticked: number;
  unticked: number;
  channels_added: number;
  channels_removed: number;
  unchanged: number;
  unavailable: number;
  /** LTV8: named, but copy-protected: left unticked. */
  drm: number;
}

export interface LiveTvChannelStream {
  stream_id: string;
  source_id: string;
  source: string;
  name: string;
  group: string | null;
  tvg_chno: string | null;
  available: boolean;
  /** LTV8: copy-protected; skipped when the channel plays. */
  drm: boolean;
}

/** A channel (`GET /api/v1/admin/livetv/libraries/{id}/channels`). */
export interface LiveTvChannel {
  id: string;
  number: string | null;
  name: string;
  group: string | null;
  hidden: boolean;
  /** Derived: any of its streams is available. */
  available: boolean;
  /** Parlour's cached copy; never the provider's address. */
  logo_url: string | null;
  provider_number: string | null;
  guide_channel_id: string | null;
  /** LTV5: how the guide link was made; null = automatic, unmatched. */
  guide_match: GuideMatch | null;
  /** In failover order. */
  streams: LiveTvChannelStream[];
}

export type BulkAction =
  | 'hide'
  | 'show'
  | 'group'
  | 'number_from'
  | 'provider_numbers'
  | 'clear_numbers'
  | 'remove';

export interface BulkReport {
  channels: number;
  changed: number;
  unnumbered: number;
}

/** "Refreshed 3 h ago · next 09:00" style facts for a source or guide. */
export function sourceState(
  s: Pick<LiveTvSource, 'schedule_stopped' | 'consecutive_failures' | 'last_checked_at'>,
): { text: string; bad: boolean } {
  if (s.schedule_stopped) {
    return {
      text: `Stopped after ${s.consecutive_failures} failed refreshes in a row`,
      bad: true,
    };
  }
  if (s.consecutive_failures > 0) {
    const n = s.consecutive_failures;
    return { text: `Failing (${n} refresh${n === 1 ? '' : 'es'} in a row)`, bad: true };
  }
  if (!s.last_checked_at) return { text: 'Not refreshed yet', bad: false };
  return { text: 'OK', bad: false };
}

// ------------------------------------------------------- live tv guide
// LTV5: Server → Live TV → Guide (XMLTV). A guide's address is never
// sent back: only its host, and whether it holds credentials.

export type GuideMatch = 'tvg_id' | 'name' | 'manual';

/** A guide source (`GET /api/v1/admin/livetv/libraries/{id}/guide-sources`). */
export interface LiveTvGuideSource {
  id: string;
  library_id: string;
  name: string;
  host: string | null;
  credentials: boolean;
  user_agent: string | null;
  /** Lower comes first when several guides list a channel. */
  priority: number;
  refresh_schedule: string;
  last_checked_at: string | null;
  last_error: string | null;
  consecutive_failures: number;
  schedule_stopped: boolean;
  next_refresh_at: string | null;
  channels: number;
  available_channels: number;
  programmes: number;
  guide_until: string | null;
  linked_channels: number;
  created_at: string;
}

/** A guide address a playlist names, offered and never added by itself. */
export interface GuideSuggestion {
  source_id: string;
  source: string;
  key: string;
  host: string | null;
  credentials: boolean;
  added: boolean;
}

export interface GuideSuggestions {
  suggestions: GuideSuggestion[];
  errors: { source_id: string; source: string; error: string }[];
}

export interface GuideMatchCounts {
  channels: number;
  by_tvg_id: number;
  by_name: number;
  manual: number;
  unmatched: number;
  changed: number;
}

export interface ChannelGuideLink {
  guide_channel_id: string;
  xmltv_id: string;
  display_name: string | null;
  guide_source_id: string;
  source: string;
  priority: number;
  /** False when its guide no longer lists it (the link is kept). */
  available: boolean;
}

export interface ChannelGuide {
  id: string;
  number: string | null;
  name: string;
  group: string | null;
  hidden: boolean;
  tvg_ids: string[];
  guide_match: GuideMatch | null;
  guide: ChannelGuideLink | null;
  now: { title: string; starts_at: string; ends_at: string } | null;
}

/** `GET /api/v1/admin/livetv/libraries/{id}/guide`. */
export interface GuideOverview {
  sources: LiveTvGuideSource[];
  counts: GuideMatchCounts;
  channels: ChannelGuide[];
}

/** A guide channel to link by hand. */
export interface GuideChannelOption {
  id: string;
  xmltv_id: string;
  display_names: string[];
  guide_source_id: string;
  source: string;
  priority: number;
  available: boolean;
  has_icon: boolean;
  programmes: number;
}

export const GUIDE_MATCH_LABELS: Record<GuideMatch, string> = {
  tvg_id: 'By tvg-id',
  name: 'By name',
  manual: 'By hand',
};

// ------------------------------------------------------- live tv (viewer)
// LTV7: the channel list, the guide and the live player
// (`/api/v1/livetv/...`). No address of a stream, guide or icon ever
// reaches these: logos and icons are Parlour's own routes.

/** A programme in a list or the guide grid. */
export interface LiveProgramme {
  id: string;
  title: string;
  subtitle: string | null;
  /** As the guide writes it (`S1 E5`, or the `onscreen` text). */
  episode: string | null;
  categories: string[];
  starts_at: string;
  ends_at: string;
  /** Parlour's cached copy of the guide's icon, when it names one. */
  icon_url: string | null;
}

/** `GET /api/v1/livetv/programmes/{id}`. */
export interface LiveProgrammeDetail extends LiveProgramme {
  description: string | null;
}

/** `GET /api/v1/livetv/channels`, in channel order. */
export interface LiveChannel {
  id: string;
  library_id: string;
  number: string | null;
  name: string;
  group: string | null;
  logo_url: string | null;
  /** Only an admin is ever sent a hidden channel. */
  hidden: boolean;
  has_guide: boolean;
  now: LiveProgramme | null;
  next: LiveProgramme | null;
}

export interface LiveNeighbour {
  id: string;
  number: string | null;
  name: string;
}

/** `GET /api/v1/livetv/channels/{id}`: with channel up and down. */
export interface LiveChannelDetail extends LiveChannel {
  up: LiveNeighbour | null;
  down: LiveNeighbour | null;
}

export interface GuideRow extends LiveChannel {
  programmes: LiveProgramme[];
}

/** `GET /api/v1/livetv/guide?library=&from=&to=`. */
export interface GuideGrid {
  from: string;
  to: string;
  now: string;
  first_start: string | null;
  last_end: string | null;
  channels: GuideRow[];
}

/** `GET /api/v1/livetv/channels/{id}/playback-info` (LTV6). */
export interface LivePlaybackInfo {
  channel_id: string;
  name: string;
  number: string | null;
  logo_url: string | null;
  stream_kind: 'hls';
  stream_url: string;
  live: boolean;
  /** Made for this player, because it can't show the channel as it is (D151). */
  converted: boolean;
  window_secs: number;
  video: { codec: string | null; width: number | null; height: number | null } | null;
  audio: { codec: string | null; channels: number | null } | null;
}

/** "101 Harbour News", or the name alone. */
export function channelLabel(c: { number: string | null; name: string }): string {
  return c.number ? `${c.number} ${c.name}` : c.name;
}

/** "20:30", in the browser's own clock. */
export function clockTime(iso: string): string {
  return new Date(iso).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
}

/** "20:30 – 21:00". */
export function timeRange(p: { starts_at: string; ends_at: string }): string {
  return `${clockTime(p.starts_at)} – ${clockTime(p.ends_at)}`;
}

// ------------------------------------------------------------ radio (LTV10)

/** What a station's stream says it is playing (its ICY title). */
export interface RadioNowPlaying {
  title: string | null;
  since: string | null;
}

/** A station as a viewer sees it (`GET /api/v1/radio/stations`). */
export interface RadioStation {
  id: string;
  library_id: string;
  number: string | null;
  name: string;
  group: string | null;
  logo_url: string | null;
  hidden: boolean;
  favourite: boolean;
  now_playing: RadioNowPlaying | null;
}

/** A station in a radio library's station list, as the admin sees it:
 *  its host, never its address. `id` is its stream's. */
export interface AdminStation {
  id: string;
  channel_id: string | null;
  name: string;
  group: string | null;
  host: string | null;
  credentials: boolean;
  stationuuid: string | null;
  has_logo: boolean;
  available: boolean;
  created_at: string;
}

/** One radio-browser.info search result: never its address. */
export interface RadioDirectoryResult {
  stationuuid: string;
  name: string;
  host: string | null;
  codec: string | null;
  bitrate: number | null;
  hls: boolean;
  countrycode: string | null;
  language: string | null;
  tags: string[];
  votes: number;
  clickcount: number;
  last_check_ok: boolean;
  playable: boolean;
  added: boolean;
  /** The page's own: why it couldn't be added. */
  refused?: string | null;
}
