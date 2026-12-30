# Parlour — Architecture

Mission, in the owner's words: *what Emby and/or Jellyfin are doing, but
better, with Rust, and something I can grow out of / grow with.*

This is how the running server is put together. The shape was decided with
the owner on 2026-11-10, before any code; sections written since then name
the task and decision that changed them. `DECISIONS.md` says why.

## 1. Shape

One Rust binary + PostgreSQL. The SvelteKit web UI is built as a static
SPA and embedded in the binary (`rust-embed`). No Node at runtime, no
Redis, no S3 requirement, no plugin runtime, no multi-node clustering.

Deployment target today: the owner's server (Oryx, D139), replacing
Emby. A Docker Compose of `parlour + postgres` is the install.

**One server per database.** No clustering also means the job queue
has no leases. Starting and stopping rely on that (T18, 2026-12-12):
- **At boot**, before any worker starts, every job still `running`
  is failed with "interrupted by a server restart", because nothing
  else can own it. Without this, a job cut short stayed `running` for
  good, and held back the next one of its kind.
- **On SIGTERM** (what `docker stop` sends) **or Ctrl-C**, the server
  stops taking connections and gives open requests 5 s. A player
  mid-stream never finishes on its own. The server then exits, and
  any job still running is failed at the next boot.
- **In Compose**, `init: true` makes Docker's init (tini) PID 1. It
  passes SIGTERM on and reaps any process left without a parent.
- **FFmpeg stops with what waits on it.** Every FFmpeg the server
  runs through `tokio::process` has its stdin closed and is killed
  when the task waiting on it ends early (`kill_on_drop`). For a
  cached copy that is the server stopping: the copy has no `.ready`
  marker, so the next request makes it again. For a subtitle
  extraction it is a minute in which nobody waited for it (D175).
  Since T29 (R8) the scans' ffprobe and the audiobook cover
  extraction run so too, each for at most 60 s
  (`parlour_catalog::PROBE_LIMIT`). One that runs past it is
  stopped, and is a probe error.

Several servers on one database would need job leases first, and a
DECISIONS entry.

## 2. Users — multi-user from day one

Friends and family connect to the owner's server; they do not run
their own. So accounts are core, not polish:

- `users` — one login per person. Invite-only creation, sign-in rate
  limiting, sessions that can be revoked.
- Device tokens (CL1, 2026-11-29): Parlour's native apps call the API
  with `Authorization: Bearer`. The token is random and only its hash
  is stored (D7), like a session. It has no expiry, is pinned to one
  profile and is never an admin. It is accepted only on the routes the
  apps use (`crate::devices::BEARER_ROUTES`), never on admin ones, and can be
  revoked on Settings → Devices. See `AUDIOBOOKS-PODCASTS.md`,
  "Device tokens (CL1)".
- `profiles` — household members under a user (e.g. kids), with
  optional PINs, their own watch state, library access, rating limits.
  A session or device is on one of them at a time. The web and the apps
  name the one they show with every request (`X-Parlour-Profile`), and
  the server refuses (412) instead of answering as another (D173).
- `watch_state` is per profile + item: position, played, favourites.
- Per-user defaults: audio language, subtitle language/mode. There
  are no quality controls (D46). T6 replaces the profile cap with
  one server upload budget (D82).
- Roles: `admin` (owner) vs normal. Admin surfaces (settings, *arr
  keys, users, jobs) are never exposed to normal users, and never on
  the public listener's unauthenticated surface.

## 3. Remote access — three routes, one server entry

For the upload budget (D82), public addresses and unreadable hops
in the trusted proxy walk count as remote. LAN addresses do not.
Tailnet addresses count unless the admin exempts the entire tailnet.

Clients store several addresses for a server and try in order:

1. LAN address
2. Tailscale address (MagicDNS name / 100.x) — the primary remote
   path; most friends/family already have Tailscale. Server owners
   should share only the Parlour host (Tailscale machine sharing /
   ACLs), not the whole tailnet.
3. Public address (DDNS/IP + port) — fallback where Tailscale is not
   practical, e.g. a Fire TV in a truck. This replaces the owner's
   current Emby pattern (public IP, port 8096 open for Emby) — but
   on Parlour's own ports, decided 2026-11-10: **8585 HTTP** (the
   one listener) and **8586 HTTPS** (reserved).

Rules for the public route: HTTPS (Parlour-served TLS or reverse
proxy), rate-limited auth, short-lived stream tokens, admin routes
not reachable without auth. Tailnet/LAN traffic is already encrypted
(WireGuard) / local.

**Which route a request came by (T19, D59).** The server decides
this from the client's address. Clients don't say which route they
used; a `network` parameter is ignored.
- **The address.** It is the connection's peer, unless that peer is
  on `PARLOUR_TRUSTED_PROXIES` (addresses or CIDR ranges; `/0`
  refused). From a listed peer, the client is the rightmost
  `X-Forwarded-For` address that isn't itself a listed proxy.
  Anyone else's `X-Forwarded-For` is ignored, so a client can't fake
  its address (`crates/server/src/client_addr.rs`).
- **What reads it.** The address feeds the login rate limiter,
  `sessions.ip`, the Activity entry for a sign-in, Now Playing's IP,
  and the network kind.
- **The network kind.** Tailscale's ranges (`100.64.0.0/10`,
  `fd7a:115c:a1e0::/48`) are the tailnet. Private, loopback and
  link-local addresses, plus IPv6 unique-local, are the LAN.
  Everything else is public. The ranges are built in, not settings.
- **Caveat.** A device at home that reaches Parlour over Tailscale
  has a tailnet address, so it counts as tailnet. The address can't
  tell "at home over Tailscale" from "away over Tailscale".

## 4. Playback — direct play first

For each (file, client, network, subtitle choice):

1. **Direct play** — serve the file with HTTP Range. The default.
2. **Remux** — codecs fine, container not: `ffmpeg -c copy` to
   HLS/fMP4 or MP4.
3. **Transcode** — codec unsupported, remote bandwidth (the source is
   above what the session can get: the client's measured throughput
   or its share of the uplink budget, D46), HDR→SDR, or subtitle
   burn-in required.

The decision is a pure function in `core` (no DB, no FFmpeg), fully
unit-testable, and it returns a *reason* that the UI shows:
`remote bandwidth`, `unsupported codec`, `HDR tonemap`,
`subtitle burn-in`.

Inputs: ffprobe data cached at scan time; an explicit per-client
capability profile (web, android-phone, android-tv/fire-tv, ios —
not User-Agent guessing), reported by the client itself, with the
static per-kind tables as the fallback (D60); session context (LAN /
tailnet / public, read through the trusted-proxy list of D59; the
session's uplink share, D46).

*The video remux, as T20 built it (2026-12-12):*
- **What it makes.** A stream copy of the file's first video stream
  and first audio stream into single-rendition fMP4 HLS (6 s
  segments), under `<cache>/remux/<file id>` (`-a<place>` after the
  id for another audio stream, D121)
  (`parlour_server::playback::remux_args`).
- **When it plays.** FFmpeg writes an *event* playlist, so the
  player starts once the first segments exist, not after the whole
  copy. The playlist grows until it ends with `#EXT-X-ENDLIST`.
- **How the playlist is served.** The server adds
  `#EXT-X-START:TIME-OFFSET=0`; otherwise a player starts a growing
  playlist near its end, as it would live TV. It sends
  `Cache-Control: no-cache`. Before the first segment, the playlist
  answers 503 with `Retry-After` and a JSON code: `remux_queued`
  (waiting for a slot) or `remux_running`.
- **What starts it.** Playback-info and the playlist request start a
  remux; segment requests only read.
- **The stamp.** A remux is stamped with its recipe and the file's
  size and mtime. A file changed in place is remuxed again, and
  nothing in its folder is served until the old copy is cleared.
- **Failures.** A failed remux answers `conversion_failed` until its
  file changes or the server restarts, the rule AB10 set for audio
  copies.
- **Limits.** At most three remuxes run at once (`MAX_REMUXES`,
  D61), and the next one waits. HEVC is tagged `hvc1`.
- **Stalls** (T30, D71). Every cache job's FFmpeg (the remux, the
  AAC remux, the audio copy) runs with `-progress pipe:1 -nostats`
  (`parlour_transcode::ffmpeg::run_watched`). One whose `out_time_us`
  and `total_size` don't move for `REMUX_STALL` (120 s) is killed.
  Its job fails as `no progress for 120 s`, its slot goes to the next
  job waiting, and the failure sticks for its stamp, as any does.
  Every failure carries the last three lines of FFmpeg's stderr, in
  the log and in `.failed`.
- **The web player.** It waits for the playlist to reach the start
  point plus 12 s. It uses hls.js wherever the browser has Media
  Source Extensions, and native HLS only without them (D61): in
  Chromium, native HLS can't play a growing playlist. Video
  playback-info carries the file's length as `duration_ms`, and the
  player reports that length while a playlist grows. So a part-made
  playlist doesn't count as the whole title.
- **Its cache.** Since T21 a remux is one of the copies the cache
  manager keeps within its budget (below).

*The plan, as T22 built it (2026-12-12; D63):*
- **The table.** `decide()` (`parlour_playback`) checks the file's
  first video and first audio stream, and its container, against the
  client's set:
  - all three play: direct play;
  - only the container doesn't: the remux above
    (`ContainerUnsupported`);
  - the sound doesn't: Transcode, `AudioCodecUnsupported`, served as
    a remux that copies the video and converts the sound;
  - the video doesn't: Transcode, `VideoCodecUnsupported`. T3 serves
    the plan below or answers 422 `unplayable` with the reason.
  - A codec the probe didn't name counts as playable.
- **The sound converted.** AAC-LC, stereo, 48 kHz, 192 kb/s
  (`AAC_SOUND`). FFmpeg's default matrix mixes 5.1 and 7.1 down.
  - This remux has its own folder (`remux-aac/<file id>`), address
    (`/api/v1/stream/{file}/hls-aac/…`) and recipe (`remux-aac-1`),
    so one file can have both copies.
  - The rest is the remux's: the event playlist, the slots, the
    stamp, the failures, room made before it starts, and the cache
    manager's `remux` kind.
  - A copy for a phone to keep (D141) uses the same streams, as one MP4
    in `download/` or `download-aac/`. It has a slot of its own and stays
    24 hours after its last use. One whose picture is converted (D146) is in
    `download-h264/`, made by the ladder's encoder in another slot, and only
    while no viewer's video is being converted.
- **The session.** Its plan names each stream's mode: the video
  `copy`, the sound `transcode`.

*What a device reports, as T23 built it (2026-12-12; D60, D64):*
- **How a client sends it.**
  `POST /api/v1/items/{id}/playback-info?client=…`, with the body
  `{"caps": {…}}`. The answer is the `GET`'s, planned from the
  report.
  - The `GET`, or a `POST` with no `caps`, plans from the client
    kind's table (`WEB_CAPS` or `NATIVE_CAPS`).
  - The answer's `decided_from` says which: `report` or `table`. So
    does the session's plan.
  - Nothing is kept: a client sends its report with each play.
- **A report.** This is headless Chromium's on Linux, as measured:

  ```json
  {"caps": {
    "direct": [
      {"container": "mp4", "video": ["h264", "vp9", "av1"],
       "audio": ["aac", "mp3", "opus", "flac"]},
      {"container": "webm", "video": ["vp8", "vp9", "av1"],
       "audio": ["opus", "vorbis"]}
    ],
    "hls": {"video": ["h264", "vp9", "av1"],
            "audio": ["aac", "opus", "flac"]},
    "ten_bit": ["h264", "vp9", "av1"],
    "hdr": []
  }}
  ```

  - `direct`: each container the device plays as a file, with the
    video and sound codecs that play in it.
  - `hls`: the codecs it decodes in Parlour's HLS. The segments are
    fMP4, so the sound is in MP4 there, whatever the file's
    container.
  - `ten_bit`: the video codecs it decodes at 10 bits.
  - `hdr`: the HDR formats it shows as HDR: `hdr10`, `hlg`,
    `dolby_vision`.
  - A part left out is empty.
- **Names.** ffprobe's, matched without case:
  - video: `h264`, `hevc`, `vp8`, `vp9`, `av1`, `mpeg2video`,
    `mpeg4`, `vc1`;
  - sound: `aac`, `mp3`, `opus`, `vorbis`, `flac`, `alac`, `ac3`,
    `eac3`, `dts`, `truehd`, `pcm_s16le`;
  - containers: `mp4` (the catalog stores MP4, M4V and MOV as `mov`,
    which `mp4` opens), `webm` (a `.webm` file: ffprobe names WebM
    and Matroska alike), `matroska`, `avi` and `mpegts` (TS and
    M2TS).
- **The plan.** `decide()` checks the file's first video and first
  sound stream against the report, in order:
  1. the video is Dolby Vision whose base layer only a Dolby Vision
     screen shows (profile 5), and `hdr` lacks `dolby_vision`:
     `HdrToneMap`, refused: it has no HDR10 or HLG picture to map
     (T29, D88). A client that sends no report doesn't show it
     either (D70);
  2. a `direct` format opens the file's container with both its
     codecs: direct play;
  3. the video isn't in `hls.video`: `VideoCodecUnsupported`, refused
     until Stage B (T22);
  4. the sound isn't in `hls.audio`: the sound converted (T22);
  5. otherwise: the remux.
  - Video of more than 8 bits also needs its codec in `ten_bit`,
    both to play as a file and in HLS (T29). The scan records each
    video's depth (§7). For a file it hasn't read yet, the rule from
    before T29 stands: HDR10 and Dolby Vision are 10-bit, and HLG
    isn't assumed to be, as some of it is 8-bit.
  - Apart from Dolby Vision profile 5, `hdr` only sets the session's
    `hdr_shown`, whether the HDR is shown as HDR. It changes no other
    plan: HDR a client can't play as it is converts, mapped to SDR
    (T4, D88).
    - When it isn't, `hdr_shown_as` says what is shown instead:
      `HDR10`, `HLG` or `SDR` (T29). Dolby Vision that the client
      doesn't show plays as its base layer: HDR10 for profiles 7 and
      8.1, and HLG for 8.4, where the report lists them. Now Playing
      shows it: "DOLBY VISION (shown as HDR10)". Any other HDR the
      client doesn't list, and Dolby Vision whose base layer isn't
      known, is `SDR`.
  - A refusal says which rule refused, in plain words
    (`parlour_playback::video_refusal`): the codec, the depth ("10-bit
    H.264, which the web player decodes only at 8 bits") or Dolby
    Vision. Then what stops the conversion (T2, D72).
- **The video transcode** (T2, D72). `parlour_playback::plan` adds to
  `decide()` what a video transcode would be:
  - HDR converts only with a tone mapper whose test passed (T4,
    D88), and only from an HDR10 or HLG picture (Dolby Vision profile
    5 stays refused);
  - no encoder whose test encode passed (T1): refused, saying so;
  - no picture size or positive duration in the catalog: refused;
  - otherwise T10's ladder for the file, cut to the encoder's rungs:
    all five for an NVIDIA card (D191); two for the others, the start
    rung and the file's best. A card makes them in HEVC for a report
    with `hardware_hevc`.
  - T3 returns `stream_kind: hls`, `video_sentence` and a master at
    `/api/v1/transcode/{transcode_id}/master.m3u8`. The player sends
    `transcode_id` back on stop so a late report from another tab
    can't end its replacement. The web session authorises the relative
    playlists, init files and segments against the file and profile.
  - The master answers 503 while waiting (`transcode_queued`) or
    starting (`transcode_running`). Once ready it points to complete
    VOD playlists. hls.js starts at the chosen position and uses T24's
    recovery rules. T22's remux still grows as an event playlist.
- **The sound** (T2, review M1). The plan reads the audio stream the
  viewer asked for (`?audio=<stream_index>`, D121), else the one in
  the profile's language, else the file's default, else the first
  (`pick_audio`). A remux maps it, in that stream's own folder; its address (`&audio=<place>`) and
  stamp (`:a<place>`) name it when it isn't the first. Playback-info
  reports it as `audio_stream_index`.
- **Picture subtitles.** Playback-info's `warnings` says when PGS,
  VobSub or DVB tracks won't be shown as they are: in the web player,
  and in any remux. Choosing one (`?subtitle=<track id>`, a track
  marked `burnable`) draws it in (T5, D87; §6).
- **Limits.**
  - A name is 1 to 32 of `a`–`z`, `0`–`9`, `_`, `.` and `-`.
  - A list has at most 64 names, and `direct` at most 16 formats.
  - The body is at most 16 KiB, else 413.
  - A report that breaks one of these is a 400 that says what is
    wrong (`capability report: …`). JSON that doesn't parse is a
    400, and JSON of the wrong shape a 422.
  - A report that names no video codec is set aside for the table.
- **The web.** `web/src/lib/caps.ts` tests the browser once per page
  load, within 2 s:
  - Media Source Extensions for HLS, as hls.js uses them;
  - MediaCapabilities for files;
  - `canPlayType`'s "probably" where an API is missing;
  - HDR only on an HDR screen. Dolby Vision is tested as profile 5
    (`dvh1.05.06`), the one profile its claim decides (T29).
  - Past 2 s it sends nothing, and the table plans. Now Playing says
    which.
- **An app** reports from its OS what its player plays, as a file
  and in HLS. Until it does, it gets the apps' table.

*Recovery and playback quality, as T24 built it (2026-12-12; D65):*
- **The stopped report's `qoe`.** A video's
  `POST /api/v1/playback/stopped` may carry what the playback
  measured, with the `session_id` its start report returned:

  ```json
  {"item_id": "…", "session_id": "…", "position_ms": 754000,
   "qoe": {"startup_ms": 820, "played_ms": 742000,
           "rebuffer_count": 2, "rebuffer_ms": 3400,
           "switch_count": 0, "dropped_frames": 12,
           "total_frames": 17800, "avg_bitrate_kbps": 4200,
           "bandwidth_kbps": 38000, "recoveries": 1,
           "error": null}}
  ```

  - All counts and times are whole numbers, none negative. The
    server rounds a fraction, and leaves out a negative number.
  - `startup_ms` is null if the video never played.
  - The frames come as a pair, or both null.
  - `avg_bitrate_kbps` is null without segments (direct play).
  - `bandwidth_kbps` is null until the player has measured something.
  - `error` names what stopped playback, if it gave up.
  - Each field is read on its own. A bad or missing one is left
    out, and the report is never refused for it.
  - The server keeps one row per session (`playback_qoe`). A second
    report for the session replaces the numbers.
  - The context comes from the session the server holds: the file,
    client, device, plan, and the kind of network (T19).
- **Where the next estimate starts.** Video playback-info gives
  `last_bandwidth_kbps`, or null: the newest `bandwidth_kbps` from the
  same device (the sign-in, or the device token) on the same kind of
  network. A player starts its bandwidth estimate there.
- **The admin's view.**
  `GET /api/v1/admin/playback/quality?before=…&limit=…`, admins
  only. It answers `{"sessions": […], "next_before": …}`, newest
  first: 50 by default, at most 200. Pass `next_before` back as
  `before` for older rows. Server → Sessions shows it under
  "Playback quality".
- **Kept 90 days.** The Activity clean-up job removes older rows,
  and its result says how many (`quality_deleted`). The table isn't
  in the bundle.
- **The web player's recovery ladder** (D65,
  `web/src/lib/recovery.ts`): `startLoad`, then `recoverMediaError`,
  then the same with `swapAudioCodec`, then a reload from the same
  position, then a plain message.
  - Each step is taken once per spell of trouble.
  - A reload comes at most once a minute.
  - A refused request (a 4xx other than 408 and 429) goes straight
    to the reload.

*The streaming cache, as T21 built it (2026-12-12; D58, D62):*
- **What it holds.** Every copy playback writes, under
  `PARLOUR_CACHE_DIR`: remuxes (`remux/<file id>[-a<place>]`), AAC copies of
  book tracks and podcast episodes (`audio-aac/<id>`), and extracted
  subtitles (`subtitles/<track id>.vtt`), and converted ladders
  (`hls/<file id>/<ladder key>/`, T13, D75). Every job writing a copy
  claims it first, and a sweep never deletes a claimed copy (R5).
  Live runs, export and import bundles, and anything else in the
  folder are left alone (`parlour_server::cache`).
- **The index.** D9's Postgres index, `cache_entries`: one row per
  copy, with its size and when it was last used. Serving a copy
  writes its use, at most once a minute. Each sweep measures the
  folders first and brings the rows in line, so the disk stays the
  truth.
- **A sweep.** Copies whose row is gone go first. Then, least
  recently used first, unpinned copies go while the cache is over its
  size (Server → Streaming, 50 GB by default) or its disk has under
  10% free. The copy of a title any profile is partway through is
  pinned (the rules of the Continue watching and Continue listening
  rows). It is kept unless the disk is still under 10% free once
  everything else is gone (D62). A copy being made, or
  served in the last 15 minutes, is never deleted. While the floor
  can't be met, a `cache_floor` notice stays up.
- **When.** 30 s after start, every 10 minutes, 5 s after a cache job
  finishes, and when an admin saves the size or asks for one. Before
  a remux starts, a sweep makes room for its file's size. If the copy
  can't fit on the disk even then, the remux isn't started: the
  playlist answers 507 `cache_full`, and starting the video again
  tries again.

Audio-only media (book tracks; downloaded podcast episodes since
POD5) has its own profiles under the same rule (AB10, CL5's profiles:
`parlour_playback::AudioProfile`): container + codec pairs per
client family, and a track a profile can't play is served as a kept
AAC-in-MP4 copy (`/api/v1/stream/{file}/aac.m4a`; an episode's is
`/api/v1/podcast-episodes/{id}/aac.m4a`). See
`AUDIOBOOKS-PODCASTS.md`, "Transcode fallback and audio profiles
(AB10)". A podcast episode that isn't downloaded is not decided at
all: its stream is a redirect to the publisher's enclosure (D32 as
amended 2026-11-27), so it plays whatever the publisher sends.

*CL5 (2026-11-30):* the audio rule now reaches offline downloads too.
CL4's download manifests take the same `?client=` and list the AAC
copy of a file the profile can't play. Native apps name `ios`, `tvos`,
`android` or `androidtv` (`firetv` is an alias of `androidtv`). A pair
is in a profile only when a source says it plays on every OS version
the profile covers; that is why the Android profile left FLAC out in
CL5. See `AUDIOBOOKS-PODCASTS.md`, "Audio capability profiles (CL5)".
The names, the per-profile table, `plan` and the fallback as a native
app sees them are in the contract doc, `docs/API-AUDIO.md` §5 (CL6).

What a profile may play is also the profile's own: D41 (2026-11-27)
gives each profile an admin-set "explicit content" flag (on by
default); off, the shows whose feed marks them explicit, and their
episodes, streams and progress, are not found for that profile.

## 5. Transcoding — all vendors, probed

FFmpeg/ffprobe run as subprocesses. Do not build a transcoding
engine; do not bind libav*.

```rust
trait HwBackend: Send + Sync {
    fn kind(&self) -> BackendKind; // nvenc | qsv | vaapi | amf | videotoolbox | software
    fn encoders(&self) -> &'static [&'static str]; // what it needs, e.g. libx264 + aac
    fn test_args(&self) -> Vec<String>; // its 1 s test encode (T1)
    fn build_args(&self, job: &Job<'_>) -> Vec<String>;
}
```

- **Software (T3, D74).** One watched FFmpeg splits the decoded
  picture to one or two libx264 High outputs with a shared 128 kb/s
  AAC-LC stereo group when there is sound. The server asks `make_room`
  for the caps × the rest of the film before each run. Runs write into
  the file's ladder in the cache (T13, D75), which outlives the
  session and is shared by every viewer of the same plan. Two software
  FFmpegs may run at once; T11's budget (D81) decides how many rungs a
  new session gets on any backend: NVENC by encoder sessions, the
  others by a timed encode's pixels a second, each less headroom. A request up to two segments ahead of a run joins
  it and waits at most 12 s, then gets 503. Any other missing segment
  starts a run at the first segment missing from there. A run stops
  20 segments past the furthest one its viewers asked for, and starts
  again at the first missing one when a viewer has fewer than 10 made
  ahead (T12, D76). See D74 for timestamp handling.
- **NVENC (T26, D77).** The same runs, ladders and window, with
  `h264_nvenc` (p4, tuned for quality, constant quality 23 under each
  rung's cap) and `scale_cuda` to 8-bit NV12. NVDEC decodes when the
  scan's facts say the card can (`card_decodes`); otherwise the CPU
  decodes and the frames are uploaded once, before the split. The sound
  stays on the CPU. A ladder's key names its backend, so the card's
  segments never mix with the CPU's. Used when its test encode passes,
  before software. `hevc_nvenc` has a test of its own (D191): when it
  passes, a device whose chip plays HEVC gets every size in it. A run
  holds an encoder session for each size, and waits for them when other
  runs have them.
- **VA-API (T26, D79).** The same runs, ladders and window, for Intel
  and AMD GPUs, on the render node `PARLOUR_VAAPI_DEVICE` (default
  `/dev/dri/renderD128`): `h264_vaapi` at a variable bitrate under
  each rung's cap, and `scale_vaapi` to 8-bit NV12. The GPU decodes
  what every VA-API GPU can (`vaapi_decodes`); otherwise the CPU
  decodes and the frames are uploaded once. Tried after NVENC and
  before software.
- **Video watchdog (T27, D83).** FFmpeg reports speed on stdout.
  After 20 s below 1.1×, the next complete set of audio and video
  fragments moves the run's viewers to a smaller ladder on the same
  backend. Their claims keep earlier fragments available for seeks.
  With one size left, Now Playing warns instead. Now Playing also
  shows each conversion's sizes, its latest speed and its FFmpeg
  command to copy (T8, D84). A separate 12 s
  deadline retries the first missing segment once even if the encoder
  keeps reporting progress.
- **Failover (T27, D78).** A run that fails before it writes a segment
  moves the viewers it hasn't served yet to the next backend whose
  test passed, at the same segment and under the same address. Now
  Playing shows the encoder and why it fell back. A backend that fails
  three sessions in a row isn't used until the next test.
- **Quick Sync (T26, D80).** The same runs, ladders and window, for
  Intel GPUs from Tiger Lake on, through oneVPL over the VA-API device:
  `h264_qsv` at a variable bitrate under each rung's cap, `scale_qsv`
  to 8-bit NV12, VA-API decoding mapped to QSV. Tried before VA-API;
  an older Intel or an AMD GPU fails its test, and VA-API is used.
- Default preference: NVENC → QSV → VAAPI → software. Owner's main
  GPU is NVIDIA (a GeForce, D48: NVENC is built first, then VAAPI,
  then QSV, after software); the design must still work on
  Intel/AMD/CPU-only hosts. The image is Debian 13's FFmpeg plus the
  VA-API drivers and oneVPL runtime, with NVIDIA through the
  container toolkit (D47; built in T25, D66). An install gives the
  container its GPU with one compose file per vendor. A present
  driver does not count as working: a backend is used only if its
  real 1 s test encode passes (T1, D67). The server tests at every
  start, which is when a new image brings a new FFmpeg or a restart a
  new driver, and when an admin asks on Server → Streaming. The
  result is kept in memory (`transcoding::TranscodeState`). Stage B
  has the software backend; T26 adds the hardware ones.
- The ABR ladder is data in `core` (`parlour_core::ladder`; T10,
  D68): H.264 High in five rungs from 360p to 1080p, the same five in
  HEVC at three fifths of the bits (D191), and one AAC stereo track at
  128 kb/s that all of them share. `Ladder::plan`
  gives a file the rungs that suit it: none bigger than the source
  or needing more bits than it has, each a real step up. There is no
  2160p rung. T3 encodes the plan; T11 counts its rungs.
- Output: HLS with fMP4 segments, keyframe-aligned to segment length
  (6 s), seek by restarting FFmpeg at the keyframe before the target.
- Throttle: transcode a buffer ahead, not the whole film. Cap
  concurrent transcodes (GPU and tonemap capacity are the limit).
- HDR→SDR: libplacebo preferred, then CPU zscale+tonemap (T4, D88).
  The vendor tonemap filters wait for a card to test on (R4).
- Log the full FFmpeg command for every session (Jellyfin's habit).
- Scratch space on SSD/tmpfs, reaped aggressively.

## 6. Subtitles — first-class, across the crates

Subtitles have no crate of their own (§10, D115).

The owner uses subtitles on most playback.

- On scan, index every subtitle stream: codec, language, forced,
  default, SDH. Extract embedded text subtitles; generate WebVTT
  copies for the web player. One run takes out all of a file's text
  tracks, and players get them while it reads the file (D175).
- Text (SRT/ASS/external): served as sidecar — no transcode.
- Picture (PGS/VobSub/DVB): clients that can render them (the native
  Android app via Media3) get them as-is; the web player cannot, so
  selecting one there means burn-in — which forces a transcode and is
  surfaced as the transcode reason. *Built in T5 (D87):* playback-info
  takes `?subtitle=<track id>`. For an embedded picture track that the
  client can't show itself (the web player always, an app whenever it
  doesn't play the file itself), the plan becomes Transcode,
  `SubtitleBurnIn`, unless the video is converted anyway, in which case
  it keeps that reason. The transcode scales the subtitle's canvas to
  the video's upright size and overlays it on the CPU before the split
  (`overlay`, then any upload to a card, whose decoder isn't used
  then). The burn is in the ladder's key. Answers carry
  `burned_subtitle_id` and mark each such track `burnable`. The web
  player's "Picture subtitles" select asks again with the choice and
  goes on from the playhead, which replaces the device's session. A
  video that can't be converted (HDR, no encoder) plays without the
  subtitle and says so. Sidecar picture tracks (`.sup`, `.idx/.sub`)
  are listed (L5, D113) but can't be drawn in yet.
- Forced-track logic: foreign-dialogue track when audio is in the
  user's language; full track otherwise.
- Languages match across naming systems (review M2, D73):
  `parlour_core::language::key` maps ISO 639-1 (`en`), both forms of
  ISO 639-2 (`deu`, Matroska's `ger`), BCP 47 tags (`pt-BR` is `pt`)
  and English names (`English`) to one key. The subtitle and audio
  picks compare keys; stored values stay as written. A sidecar's
  language may be any of these (`Movie.zh-Hans.forced.srt`), and `hi`
  after a language is Bazarr's hearing-impaired mark.
- OpenSubtitles download is a background job, never in the play path.

## 7. Catalog and scanning

- Libraries are typed (`movies`, `shows`, later `audiobooks`,
  `ebooks`, `music`, `podcasts`, `livetv`) but share one catalog:
  `media_items` (deterministic content ID, so rescans are idempotent)
  + `media_files` (one item : many files) +
  `media_streams` (ffprobe output, incl. subtitle streams).
  *Podcasts are the exception (POD1, 2026-11-26):* a show and its
  episodes come from a feed, not a scan, so they live in their own
  `podcasts` / `podcast_episodes` tables inside a `podcasts` library,
  reached through the same per-library grants. Episode progress
  shares `book_progress` with books (D29). See
  `AUDIOBOOKS-PODCASTS.md`, "Schema (POD1)". The rows are filled
  from the feed by a `refresh_podcasts` job on the Postgres queue,
  not by the scanner (POD2, "Feed fetch and parse (POD2)"). The same
  job downloads episodes into the podcasts library's folder, a
  writable store Parlour owns (never a media mount), and applies
  each show's retention. A podcasts library is never scanned (POD3,
  "Episode download and retention (POD3)"). Admins add shows by
  feed address or OPML on Server → Podcasts, where the feed is read
  before anything is stored (POD4, "Managing feeds (POD4)"), or from
  a search of Apple's podcast directory that only the server makes
  (POD7, "Directory search (POD7)").
  A `fetch_transcripts` job, with a worker of its own, stores the
  transcripts feeds list as passages that can be read and searched
  (P2.0-2, "Transcripts and search (P2.0-2)").
  Listeners reach shows through `/api/v1/podcasts` and
  `/api/v1/podcast-episodes` (POD5, "Native API (POD5)"): a
  downloaded episode streams from the store with Range, one that
  isn't redirects to its enclosure, and progress and listening
  sessions are the books' own (`book_progress`,
  `listening_sessions`, each with an `episode_id`). The web's podcast
  pages and episode player (POD6, "Web pages and player (POD6)") read
  that API; a show's artwork is fetched by the server into the
  artwork cache at each check and served from Parlour (never
  hot-linked), and an episode's chapters are read server-side from
  its download or the feed's chapter list. Playlists (a profile's
  own: books, episodes or songs of one library, or films and shows'
  episodes of any, D189), collections (a library's,
  books only, admins make them) and bookmarks (a profile's, in a book)
  are their own tables keyed to `media_items` and `podcast_episodes`
  (POD8, D35; "Playlists, collections and bookmarks (POD8)"); the Up
  Next queue stays on the device. A native app catches up on all of
  that in one call, `GET /api/v1/sync?cursor=` (CL2, "One sync
  endpoint (CL2)"): it reads each row's server-time `updated_at`, and
  deletes leave rows in `sync_tombstones`, written by database
  triggers so cascades count too. This is the schema's only use of
  triggers. An app uploads the listening sessions it recorded offline
  with `POST /api/v1/listening/sessions` (CL3, "Listening sessions
  (CL3)"). They become ordinary `listening_sessions` rows, with the
  app's own times and a server-time `updated_at`, so the sync feed and
  the stats take them as live ones. An upload never writes progress.
  For offline listening (CL4, "Offline (CL4)") an app asks a book's or
  an episode's download manifest (`GET …/download`): the files, their
  sizes and whole-file SHA-256s, cached in `offline_file_hashes` by
  path, size and modification time. It replays the progress it
  recorded offline with `POST /api/v1/sync/progress`, which keeps the
  newer of the app's and the stored client time (the online `PUT`
  stays last-arrival-wins) and stamps the server's `updated_at`, so
  the sync feed carries it.
  *Live TV is the other exception (LTV1, 2026-12-01; D42):* a
  channel has no file, so it is not a `media_items` row. A `livetv`
  library has no root folders. The library API refuses them, its
  kind can't change, and the scanner leaves it alone. It is reached
  through the normal grants, with no per-channel access. Its rows
  live in seven tables:
  - `livetv_sources`: playlists and tuners, with secret-bearing
    addresses;
  - `livetv_streams`: each source's entries, kept across refreshes
    by D43's identity key, and marked unavailable rather than
    deleted;
  - `livetv_channels`, with `livetv_channel_streams`: what the
    library carries, each channel with its streams in failover order;
  - `livetv_guide_sources`, `livetv_guide_channels` and
    `livetv_programmes`: the XMLTV guide.

  The migration's header comment is the column-by-column spec. The
  build is TODO.md Phase 13: refresh is per source and daily by
  default (D43), and playback is a server-side proxied remux (D44).
  A playlist is read by `parlour_catalog::livetv_m3u` (LTV2). It is
  pure and fixture-tested, as POD2's feed parser is, and returns
  entries shaped as `livetv_streams` rows plus the header's guide
  address. A file that isn't an M3U is an error, never an empty list.
  A source is refreshed by a `refresh_livetv` job on the Postgres
  queue, with a worker of its own, queued by the podcast checks'
  once-a-minute tick on the source's cron or by "refresh now"
  (LTV3, `parlour_catalog::livetv_refresh`). A failed, unreadable or
  empty playlist changes no row. An applied one matches entries by
  D43's identity key, then by URL. Gone streams are marked
  unavailable and kept, with their channels and picks.
  Channel management (LTV4) is `parlour_catalog::livetv_channels`
  (the rules) and `parlour_server::livetv_admin` (the admin routes,
  Server → Live TV): sources, ticking in `chosen` mode with ordered
  include/exclude filters, numbering, editing, merging streams from
  several sources into one channel in failover order, and logos
  cached in the artwork dir (`livetv/<channel>/`) and served by
  Parlour. No page or API answer carries a source's address or a
  stream's URL; a source shows only its host.
  The guide (LTV5) is XMLTV: `parlour_catalog::livetv_xmltv` parses a
  guide as a stream of events, keeping only the window (about 6 hours
  back to 14 days ahead); `parlour_catalog::livetv_guide` refreshes a
  guide source (its own `refresh_livetv_guide` job and worker, on the
  same tick and guard as a playlist), prunes the window on the
  15-minute tick, and matches channels to guide channels (`tvg-id`,
  then a normalised name, by the sources' priority; a link set by
  hand is `livetv_channels.guide_match = 'manual'`).
  `parlour_server::livetv_guide` holds the job, Activity and the admin
  routes (Server → Live TV → Guide). A playlist's `url-tvg` is only
  ever offered, by host, and added by the admin.
  Playback (LTV6, D44) is a server-side proxied remux with no direct
  path. `parlour_server::live_runner` keeps one run per watched
  channel: it tries the channel's streams in failover order, within
  each source's `max_streams` (a 503 or HDHomeRun error 805 reads as
  busy), opens the upstream itself and pipes it into one
  `ffmpeg -c copy` writing a sliding-window HLS (MPEG-TS segments,
  24 s) in `<cache>/live/<channel>/<run>`, shared by every viewer and
  stopped after an idle grace or a 30-second stall. It is separate from the VOD remux
  cache. `parlour_server::livetv_play` holds the routes:
  playback-info (which waits for the first playlist; for codecs the
  client can't decode, `parlour_playback::live_refusal`, it has
  `parlour_server::live_convert` make H.264 and AAC from the run's own
  window, D151) and the HLS, under a channel-scoped stream token. Live sessions
  ride the playback reports with `channel_id`: Now Playing, Activity
  and the admin stop, and no `user_data`.
  The viewer's side (LTV7) is `parlour_server::livetv_viewer`: the
  channel list with now/next, a channel with its up/down neighbours
  (LTV4's order, wrapping), the guide grid over a stretch of up to 36
  hours, a programme's detail, and its icon, cached in
  `ARTWORK_DIR/livetv/icons` the first time a viewer needs it and
  pruned hourly; every list follows LTV6's access rule. The web has
  Live TV → Channels (`/livetv`), Guide (`/livetv/guide`) and the live
  player (`/watch/live/{id}`), whose rules (`$lib/liveMode`: seeking
  held to the live window, none of the item player's features) are
  tested by `npm test`.
  The optional inputs (LTV8, D42: off until the admin adds them) are
  an HDHomeRun tuner, a source kind of its own added by address with
  no network discovery (`parlour_catalog::livetv_hdhomerun` reads its
  `discover.json` and `lineup.json` into the M3U parser's shape, so
  LTV3's refresh applies a lineup as it does a playlist; its
  `TunerCount` is the source's `max_streams`; a lineup's `drm`
  channels are listed and never played), and the Dispatcharr preset
  (`parlour_server::livetv_inputs`), which makes a playlist source and
  a guide source from Dispatcharr's two links. Parlour is never a
  client of Dispatcharr's API.
  The admin guide and the API contract for all of the above are
  `docs/LIVE-TV.md` (LTV9): every route, its auth and shapes, the
  jobs, Activity kinds, notices and refusal sentences.
  *Internet radio (LTV10, 2026-12-02)* is a library kind of its own,
  `radio`, on the same tables: a station is a `livetv_channels` row
  of a radio library, so TV's lists, guide and channel up/down (which
  select `livetv` libraries) never show one, and grants give a
  profile radio without TV. Its sources are M3U playlists of stations
  and a station list kept by hand (a `stations` source with no
  address, never refreshed), filled by address or from
  radio-browser.info's search (`parlour_catalog::radio`). A station
  plays through D44's runner as audio-only HLS; the runner asks it for
  ICY metadata and keeps its `StreamTitle` as what it is playing.
  Favourites are each profile's own (`radio_favourites`). The web has
  Radio → Stations (`/radio`, with a player bar) and Server → Live TV
  → Radio stations. `docs/LIVE-TV.md` Part 3 documents it.
- Segments (Phase 9, D15): `media_segments` holds intro / credits /
  recap spans per item — one row per (item, kind, source), sources
  `chapters`, `fingerprint`, `manual`, `heuristic`, each with a 0–1
  confidence. Detectors write only their own source's rows; the read
  path (`parlour_playback::effective_segments`) hands the player at
  most one segment per kind: nothing for a kind an admin marked as
  having none (SEG4, D21); otherwise manual always wins, whatever
  its stored confidence; otherwise the highest-confidence automatic
  row at or above the 0.6 floor (D17), ties going to the earlier
  detector (chapters, fingerprint, heuristic). `playback-info`
  returns the result as `segments`.
- Segment detection, the cheap pass (SEG2, D17–D19;
  `parlour_catalog::segments`): a finished scan queues
  `detect_segments` for its library when an episode's playback file
  is new or changed — `media_files.segments_detected_at` stays NULL
  until the job has looked at that exact file, and the scanner
  clears it on every re-probe. The job has a worker of its own, so a
  long first pass never delays scans. Per file: chapters titled with
  the whole word intro / opening / credits → source `chapters` at
  1.0 (D19: a title naming both, "Opening Credits", is the intro;
  of several chapters naming one kind, the earliest wins); for a
  kind the chapters left open, ffmpeg `blackdetect` +
  `silencedetect` over the first 300 s (intro) and the last 600 s
  (credits), where a break is a black run and a silence run at most
  2 s apart and spans follow D18 (D19: of several qualifying
  credits spans, the one nearest the end wins) → source
  `heuristic` at 0.5: stored for the SEG4 editor and SEG3, never
  served. Each run replaces its own rows for intro and credits (a
  changed file loses the old file's spans); manual and fingerprint
  rows are never touched. A tool that fails on one file is listed on
  the job and not retried until the file changes; ffmpeg/ffprobe
  that cannot start at all fails the job and leaves the files queued.
- Segment detection, the fingerprint pass (SEG3, D20;
  `parlour_catalog::fingerprint`): the same job then re-matches, as
  a whole, every season with a new or changed episode — the job
  works season by season, and a season's files are marked as looked
  at only together with its fingerprint rows, so a job that stops
  part-way leaves them queued. Each usable episode (an audio stream
  and a known length) is fingerprinted with ffmpeg's chromaprint
  muxer (`-ac 1 -ar 11025 -f chromaprint -fp_format raw`: one 32-bit
  point per 0.124 s) over two windows — the head, the first 25 %
  capped at 10 minutes, for the intro; the tail, the last 600 s, for
  the credits. Prints are cached in `audio_fingerprints`, keyed by
  the SHA-256 of the file's size plus its first and last 4 MiB;
  `media_files.file_hash` links a file to its print and is cleared
  by the scanner on re-probe; prints no file row references are
  deleted at the end of each job. Matching tries every alignment of
  every pair of episodes: points match within 6 of 32 bits, a shared
  stretch jumps gaps up to 1 s, needs 80 % of its points matching
  and — the silence guard — half of them distinct values (silence
  and steady tones print one repeated value). The same stretch at
  neighbouring alignments counts once. Intro candidates are 15–120 s
  long; credits candidates at least 15 s, ending within the last
  120 s. Each episode keeps the stretch of its own audio the most
  other episodes share (candidates agree when they overlap by half
  the shorter one; ties: the earliest intro, the credits nearest the
  end, after D18/D19), with median edges, at confidence = quality ×
  (1 − 0.5ⁿ) for n sharing episodes; below 0.6 nothing is stored,
  and seasons with fewer than 3 usable episodes are not matched — a
  re-match then clears the season's fingerprint rows. Rows are
  written as source `fingerprint` only for kinds the chapters left
  open; manual, chapter and heuristic rows are never touched.
  Measured on synthetic episodes, edges land within 1.4 s of the
  truth, nearly always early; release-build matching costs ~26 ms
  per pair of 600 s windows (a 24-episode season: ~7 s per window).
- Segment editor (SEG4, D21; `crates/server/src/segments.rs`,
  `web/src/lib/SegmentEditor.svelte`): an admin-only Segments
  section on the item page for any item with a playable file —
  movies included, though detection only covers episodes.
  `GET /api/v1/admin/items/{id}/segments` lists every stored row
  with what it means for playback now (used; overridden by the
  admin's times; hidden by a marker; below the floor; outranked)
  and the playback file the times are in — the first available
  file by relative path, then path, as detection and playback-info
  pick it. `PUT …/segments/{kind}` `{start_ms, end_ms}` sets the
  kind's `manual` row (confidence 1.0), checked only for
  0 ≤ start < end ≤ the file's length (a file of unknown length
  can't take times); D17/D18's lengths and positions don't apply
  and kinds may overlap. `DELETE …/segments/{kind}/{source}`
  deletes one listed row: a manual row — times or marker — is
  removed, and detection decides that kind again; a detected row
  is kept (detection owns it and would write it back) and the
  kind's manual "no segment here" marker is stored instead,
  unless the admin's own times already override that kind (409).
  A marker is a manual row with NULL times (migration
  `20261119000000_segment_markers.sql`: only manual rows may lack
  times, and then both); since one row per (item, kind, source)
  exists, a kind holds the admin's times or the admin's "none",
  never both. It beats every automatic source in
  `effective_segments`, including rows a later detection run
  writes. playback-info and the editor read through one path
  (`segments::effective_for`), so "used by the player" in the
  editor is what the player gets. Edits write no activity row,
  like the MD4 manual match. "Preview from here" links to
  `/watch/[id]?preview=<ms>`: the player opens at that time with
  no resume prompt and sends no start / progress / stopped
  report — so no position, played mark, play count, Now Playing
  session or activity line. The mode only suppresses the
  viewer's own reports, which a client could always skip; the
  stream is authorised exactly as for normal playback.
- Skip in the player (SEG5, D22; `web/src/lib/skip.ts`, the
  player in `web/src/routes/watch/[id]/+page.svelte`):
  playback-info also returns the active profile's
  `segment_skip` (`button` | `auto` | `off`, Preferences →
  Playback), read on every call like the subtitle pick, so a
  change made on another device applies to the next playback.
  The segment at the playhead is the one with start ≤ t < end
  (kinds may overlap: then the one that started first). At the
  media's end, as the browser measures it, there is none, even
  when a stored end lies past it: ffprobe's file length, which
  bounds manual times and "to the end" spans, can run longer
  than what the browser plays — an MKV whose subtitles outlast
  the picture is remuxed without them — and a Skip Credits
  button must not linger once playback has ended.
  `button` offers Skip Recap / Skip Intro / Skip Credits while
  the playhead is inside a segment, paused or playing; `off`
  offers nothing; `auto` skips a segment the first time
  playback reaches it — playback starting inside it included;
  a paused playhead waits for play — shows "Skipped the
  intro" for 4 s, and never skips that segment by itself again
  in that playback: back inside, it plays and the button is
  offered. Nothing is offered or skipped before the opening
  seek (resume or preview) has happened. A skip lands on the
  segment's end. A segment ending within 1 s of the media's
  end runs to the end of the file (its times are on ffprobe's
  clock, the media's length on the browser's), so the skip
  ends playback there and the player sends the stopped report
  itself — Chrome fires `ended` after a seek to the end only
  while playing — once, whatever `ended` does afterwards; the
  item is then played under the usual ≥ 90 % rule. A preview
  never skips by itself and always offers the button. Full
  screen is the player area, not the `<video>`, so the button
  stays in view: F and a new corner button toggle it (the
  button fades with the browser's controls: 3 s after playback
  starts or the pointer last moved over the player).
  Where the player area can go full screen, Chromium's own
  full-screen button is turned off with
  `controlslist="nofullscreen"` — which in Chrome 151 only
  greys it out, and also turns off double-click full screen —
  and hidden with `::-webkit-media-controls-fullscreen-button`.
  Firefox and Safari keep theirs, which shows the bare video
  without the Skip button.
- Autoplay next episode (SEG6, D23; `web/src/lib/autoplay.ts`,
  `web/src/lib/NextEpisodeCard.svelte`, the player, and
  `discover::next_episode`): playback-info also returns
  `next_episode` and the active profile's `autoplay_next`
  (Preferences → Playback, default on), read on every call
  like `segment_skip`. `next_episode` is the episode after
  this one in series order — (season, episode) above the
  current one, so specials (season 0) lead into season 1 and
  never follow it — played or not, skipping episodes with no
  available file (playback-info would refuse them), within
  the same series and libraries the profile can reach; null
  for a movie, the last episode, and episodes without both
  numbers. It is shaped like a Home Next Up row (series
  title, poster pick) and sent whatever `autoplay_next`
  says. Home's Next Up query is not used: it starts after the
  furthest episode watched, so a rewatch would never roll.
  In the player, with autoplay on, a next episode, and not
  a preview, the countdown card is up while the playhead is
  in the credits — from their start to their end, or on to
  the end of the file when they run there (1 s slack, as for
  skips) — and once the media is at its end (ended, or a
  paused seek to the end, which Chrome doesn't mark ended).
  It counts 10 s while the video plays or has ended and
  waits while it is paused; leaving that stretch takes it
  down, and coming back starts the count again. The card
  shows the series poster (a Next Up tile's pick, else a
  letter tile), the show, `S1:E2 · Title`, "Starts in N s"
  and a draining bar, with Play now and Cancel; on phones
  (up to 600 px wide) it keeps to two rows — the episode,
  then the count beside the buttons — so it fits a 16:9
  player above the browser's controls. While
  autoplay is on, the credits get neither the Skip button
  nor the automatic skip — the card's Play now does the
  skipping. Cancel ends autoplay for that playback: no card
  again, and the credits get the Skip button whatever the
  mode. Play now, or the count running out, rolls: the old
  episode's stopped report goes first, at the end of the
  file when the playhead is in credits that run there (so
  the ≥ 90 % rule marks it played, as a Skip Credits would)
  and otherwise at the playhead; then the next episode's
  playback-info is fetched and its stream loads into the
  same `<video>` — so full screen stays — from its resume
  point with no prompt (a watched episode's is 0, D183), and
  its start report goes out once it plays from there. The
  URL moves with `goto(…, { replaceState: true })`; the
  root layout keys pages on their path, so the player tells
  it (`web/src/lib/viewKey.svelte.ts`) which paths it has
  carried its page to, and those keep its key until the
  page goes away. Back, Forward and reload then land on the
  episode the URL names, and no history entry is added.
  Answers to reports about an episode the player has rolled
  on from are ignored, and a report that can't reach the
  server never holds a roll up. If the next episode's
  details can't be fetched, the old one stays, paused, and
  an overlay says why; if its stream doesn't start (a remux
  that never becomes ready), the player is left empty under
  the new episode with the same overlay.
- Still-watching prompt (SEG7, D24; `web/src/lib/stillWatching.ts`,
  the card and the player — web only, nothing on the server):
  the player page keeps one count, the rolls its countdown
  fired since anybody last touched the player. A roll keeps the
  page, so the count carries across it; a reload, Back /
  Forward or another item mounts a new page and starts it
  over. At 3 (fixed; no preference — it applies whenever
  autoplay does, and never in a preview) the card comes up at
  its usual moments asking "Still watching?" instead of
  counting down: `Autoplay.step` is *held* — the card is up,
  nothing counts, nothing fires — for as long as it takes,
  while the episode plays out to its end and the usual stopped
  report (so it counts as played) and nothing else plays. The
  same two buttons read Keep watching (Play now: rolls at once)
  and Stop (Cancel), and stay the same elements either way.
  Play now, Keep watching, Stop and Cancel are interactions:
  they start the count over, and their rolls don't count. Any
  other interaction starts it over too, and turns an asking
  card back into the countdown from a full 10 s. What counts
  (`watchForViewer`): `keydown`, `pointerdown`, `click` and
  `wheel` anywhere on the page (window, capture phase) —
  pointer movement doesn't, so on a TV whose remote moves a
  cursor only the click counts; `fullscreenchange` (the
  browser keeps the Esc that leaves full screen from the
  page); picture-in-picture opening or closing; and `play`,
  `pause`, `seeking` and `volumechange` on the `<video>` that
  the page's script didn't cause. To know which those are,
  `OwnActions.adopt` wraps the element's `play()`, `pause()`,
  `load()` and its `currentTime` and `src` setters (own
  properties on that one element, removed when the page goes),
  so every call from page script — the player's own (the roll's
  pause and play, automatic skips, the resume seek) and
  hls.js's, which seeks at a stream's start and over buffer
  holes and announces only some of it — expects the one event
  it causes: `play` when it starts paused media, `pause` when it
  pauses playing media, `seeking` when a seek starts. An
  unexpected event came from outside page script: the
  browser's own controls, media keys, picture-in-picture. The
  `pause` the browser sends when media plays to its end (it
  has `ended` set) is not an interaction. A new source (`src`,
  `load()`) drops the element's queued events, so the
  expectations go with them at that moment — not at `emptied`,
  which arrives after the roll has already called `play()` on
  the next episode. A `seeked` with no seek left running
  clears any seek still expected. A pointer press or Enter on
  the card's own buttons (`data-card-button`) is left to the
  button, which counts when it acts, so an asking card never
  changes under the pointer before the click lands.
- Audiobooks (Phase 10, AB1–AB5; `parlour_catalog::audiobooks`,
  `crates/server/src/audiobooks.rs`, spec
  `docs/AUDIOBOOKS-PODCASTS.md`): an `audiobooks` library is
  scanned into the same catalog — a book is a top-level
  `media_items` row of kind `audiobook`, its tracks are its
  `media_files` in `track_index` order, its chapters are
  `book_chapters` rows on the book-global timeline (ms from the
  start of track 0), and authors / narrators are `people` with
  roles `author` / `narrator`. Every folder holding audio is a
  book; `CD 1` / `Disc 2` / `Part 3` folders fold into their
  parent; a loose root file is a book. Metadata is merged from the
  book's local sources in a per-library precedence order (folder,
  first track's tags, `.nfo`, `desc.txt`/`reader.txt`, `.opf`,
  ABS's `metadata.json`, `book.parlour.json`; AB6, D30,
  `parlour_catalog::book_meta` / `book_sync`), plus an admin's
  manual match against Google Books or Open Library
  (`parlour_metadata::books`), kept server-side in `book_sidecars`;
  embedded cover art is extracted into the artwork cache (whose
  pictures are sent at the size a page shows, D166) when the
  folder has no image. A book with any new, changed
  or missing file is re-probed and rebuilt whole; unchanged books
  are skipped. Listening progress is `book_progress`, per profile
  + book: one book-global position (clamped to the book), an
  explicit `finished` flag, `last_listened_at`; last write wins.
  Its own table, so no video query changed; scope, storage and
  the finished rule were the open D29 — decided 2026-11-24 to
  mirror Audiobookshelf (per profile, own table shared later
  with podcast episodes, auto-finish under a threshold); the
  changes are follow-up AB11. The native API is
  `/api/v1/audiobooks` (list, detail with tracks + chapters,
  Range streaming per track, progress get/put/delete and a bulk
  `?since=` pull); track URLs reuse `/api/v1/stream/{file_id}`
  and its tokens. There is no Audiobookshelf-compatible surface,
  and by D26 (2026-11-24) there never will be.
- Scanner: `notify` watcher for local disks + *arr webhooks/history
  polling for targeted rescans + a periodic full scan. Skip unchanged
  files by (path, size, mtime) fingerprint before probing.
- *What the probe records about video, as T29 built it (2026-12-14;
  D70):*
  - **Each video stream's facts**, in `media_streams`, null when the
    probe can't tell and for sound:
    - `bit_depth`: ffprobe's `bits_per_raw_sample` when it gives one
      (H.264 does, HEVC doesn't), else the pixel format's
      (`yuv420p10le` is 10, `p010le` 10, `yuv420p12le` 12);
    - `dv_profile` and `dv_compat`: the Dolby Vision configuration
      record's profile and base-layer compatibility id (0 none, 1
      HDR10, 2 SDR, 4 HLG, 6 Ultra HD Blu-ray HDR10). Profile 5 has
      none; 7 and 8.1 carry HDR10, 8.4 HLG;
    - `frame_rate`: the average rate, to 3 places (23.976);
    - `rotation`: the display matrix's, in degrees counter-clockwise,
      in (-180, 180]; 0 when the file has none.
    - The playback plan reads the depth and the Dolby Vision record
      (§4). The frame rate and rotation are for the transcoder
      (T3).
  - **The probe's version.** `media_files.probe_version` is the
    `parlour_catalog::PROBE_VERSION` that read the file. A scan
    probes an unchanged video file again when its version is older,
    once, so a probe that learns to read more fills in what the
    catalog already holds. Rows from before T29 are version 0.
    - Only what the probe gives is replaced: the container, the
      duration and the streams. The file's subtitle tracks keep their
      ids, which the subtitle cache files its copies under (T21), and
      its segment detection and fingerprint stand: the bytes are the
      same.
    - A re-probe that fails leaves a file that read well as it was,
      to be tried at the next scan. A file whose probe had failed
      takes the new error and version, as a failed probe of a changed
      file does. It is tried again once a day (D171).
    - The scan's report counts them apart: `reprobed_files`, with
      `probed_files` for new and changed files.
  - **The parser's version.** `media_files.parse_version` does the same
    for names, with `parlour_catalog::PARSE_VERSION`. An unchanged file
    whose version is older has its name read again, once, without a
    probe. When the name now gives another item, a film or show is
    renamed in place if all its files agree (D134), and otherwise the
    file moves with its history (D117), counted as `moved_files`.
    Anything else keeps its item and title.
  - **A renamed file.** Before that, a file that is gone and a new one
    of the same size and date are taken for one file: its row gets the
    new path, and its name is read again (D171).
  - **A time limit.** Each ffprobe, and each audiobook cover
    extraction, runs for at most `PROBE_LIMIT` (60 s) and is then
    stopped (R8). That is a probe error, as a failed probe is.
    `PARLOUR_FFPROBE` and `PARLOUR_FFMPEG` name the tools, for both.
- Filenames follow the *arr / TRaSH conventions the owner already
  uses; TMDB/TVDB IDs in folder names are a primary match signal.
- Metadata behind traits: TMDB, TheTVDB first; MusicBrainz,
  Audnexus, OpenLibrary when those library types land.
- Emby migration: a one-off importer for watched state / progress /
  favourites per user, so the household does not lose Continue
  Watching at cutover.

## 8. Integrations — built in, server-side only

- Sonarr / Radarr / Lidarr (`/api/v3`, `X-Api-Key`), Prowlarr
  (`/api/v1`), qBittorrent WebUI API (cookie auth, read-mostly).
- Requests live in Parlour: search → library check → owner approval /
  quota → route to the right *arr app → status reconciliation →
  notify. This replaces the separate Discord bot + book pipeline
  over time; a Discord bot (poise on serenity) can run in the same
  binary, feature-flagged, speaking to the same request service.
- Books have no *arr app (Readarr is retired): keep the manual
  Prowlarr → qBittorrent → library flow inside the requests UI.
- Integration credentials are never shown to normal users and never
  sent to clients. TMDB's key (`PARLOUR_TMDB_API_KEY`) and Emby's, for
  the cutover import (`PARLOUR_EMBY_API_KEY`), come from environment
  variables. The *arr, Prowlarr and qBittorrent credentials an admin
  sets on Server → Integrations are stored in the database, sealed
  with AES-256-GCM under `PARLOUR_INTEGRATION_KEY`
  (`server::integrations`).
- Apple's podcast directory (the iTunes Search API, no key; D31) is
  asked by the server for an admin's search on Server → Podcasts
  (POD7). Pages never call it, and a feed address typed as a query
  is refused before anything is sent.

## 9. Clients

| Client | Tech | When | Notes |
|---|---|---|---|
| Web | SvelteKit SPA, embedded | Phase 1 | The reference UI; HLS.js / native HLS |
| Android phone + TV / Fire TV | Kotlin, Media3 | Phase 3 | One codebase; phone build may add offline downloads, **TV build is streaming-only**; no Google Play Services dependencies (Fire OS has none) — no FCM, no Cast as a hard dependency |
| iOS / tvOS | Swift, AVPlayer | Phase 6 | Last, deliberately |

Distribution: sideloading always works on Fire OS devices. The
Android/Fire TV app is planned for the **Amazon Appstore** (Canada
first) so friends/family can install it easily. Store reviewers get
a **separate demo server** with public-domain sample media and a
test account — never access to the owner's real server or library.

Newer Vega OS Fire TV sticks do not run Android apps and do not
allow sideloading; supporting them is a separate, later decision.

## 10. Code layout

The layout as built (review L8, D115). The first draft planned one
crate per subsystem; the HTTP-facing half of each subsystem grew in
`server` instead, next to the routes and the state it shares.

```
parlour/
  Cargo.toml                  # workspace
  crates/
    server/                   # the `parlour` binary and library: config, startup,
                              #   routes, auth, sessions, HLS and remux caches,
                              #   subtitle extraction, live runner, requests,
                              #   integrations, import/export bundles, most SQL
    core/                     # no I/O: library and client kinds, playback plans,
                              #   segments, the ABR ladder, language keys
    db/                       # the pool and the embedded migrations, nothing more
    catalog/                  # scanning (walk, parse, ffprobe, sidecars, NFOs),
                              #   Emby import, podcasts, audiobooks, Live TV and
                              #   radio sources, recommendations, and their SQL
    playback/                 # pure decisions: direct play / remux / transcode,
                              #   audio and subtitle picks, the plain-words reasons
    transcode/                # FFmpeg and ffprobe runs, the encoder backends,
                              #   T1's test encode (D67)
    metadata/                 # provider clients: TMDB, TVDB, book sources
    jobs/                     # the Postgres job queue
    discord/                  # optional bot, built with `--features discord`
    mcp/                      # `parlour-mcp`, test tools over HTTP (D107, D108)
  web/                        # SvelteKit 2 / Svelte 5, adapter-static, embedded
  migrations/                 # timestamped SQL, append-only, never renumber
  clients/
    spike/                    # Kotlin Multiplatform: the shared client and iOS UI
    android/                  # phone and TV/Fire TV flavours (D12)
    ios/                      # the Household TestFlight shell (D106)
  scripts/                    # run-flows.sh, private-checks.sh
  Dockerfile                  # Debian 13: FFmpeg 7.1, VA-API drivers, oneVPL (D66)
  docker-compose.yml          # parlour + postgres, CPU only
  docker-compose.nvidia.yml   # a GPU, opt-in: one file per vendor,
  docker-compose.intel.yml    #   named in .env's COMPOSE_FILE
  docker-compose.amd.yml
  docs/
```

Which crate may use which:

| Crate | Uses | Holds SQL |
|---|---|---|
| `core` | nothing | no |
| `db` | `core` | migrations only |
| `jobs` | `db` | the job table |
| `playback`, `transcode` | `core` | no |
| `metadata` | nothing | no |
| `catalog` | `core`, `db`, `jobs`, `metadata` | yes |
| `discord`, `mcp` | nothing (`mcp` talks HTTP) | no |
| `server` | all of the above but `mcp` | yes |

Rules:

- `core`, `playback` and `metadata` do no database work, and
  `core` and `playback` do no I/O at all. A decision that needs a
  fact from the database gets it as an argument.
- Queries are literal SQL strings in the module that owns the rows
  (AGENTS.md). `db` doesn't wrap them; a shared query lives with the
  rows it reads, such as `catalog::scan` for files and tracks.
- Work the scanner or a job does goes in `catalog`; work a request
  does goes in `server`. FFmpeg is started the way
  `transcode::ffmpeg::run` starts it (AGENTS.md).
- Subtitles have no crate of their own. Scanning finds tracks
  (`catalog::walk`, `catalog::probe`), `playback` picks one, and
  `server::playback` extracts WebVTT and asks for burn-in (§6).
- Integrations have no crate of their own. Their clients,
  credentials and request routing are `server::integrations` and
  `server::requests` (§8).
- A compatibility API (Jellyfin, Audiobookshelf), if one is ever
  built, is a view over the same tables and owns no data.

## 11. Growth — what "grow out" means in practice

- New library types: add a kind + a metadata provider + UI section.
  Live TV (D42, TODO Phase 13) takes that shape. The kind is
  `livetv`, reached by the normal grants. Its sources are M3U
  playlists, with HDHomeRun and Dispatcharr as optional inputs. Its
  "metadata provider" is an XMLTV guide, matched to channels. Its UI
  sections are Server → Live TV for the admin, and channels, a guide
  and the player's live mode for viewers. It also adds a refresh job
  kind and a live playback path. D44 (2026-12-01) makes that path a
  server-side proxied remux: one live, sliding-window HLS stream
  per watched channel, shared by its viewers. As built (LTV1–LTV8),
  it is documented for admins and API readers in `docs/LIVE-TV.md`.
  Internet radio (LTV10) is a second kind, `radio`, on the same
  tables and runner: stations with no picture, an ICY title for
  "now playing", radio-browser.info as its directory, and no guide
  (`docs/LIVE-TV.md` Part 3).
- New hardware: add one `HwBackend`.
- New clients: implement `/api/v1` + a capability profile.
- New integrations: add a service to `server::integrations` and, if
  it takes requests, a route in `server::requests`.
- None of those should touch playback decisions, watch state, or
  the job queue. If one does, the boundary is wrong — fix the
  boundary, not the feature.

Explicitly not planned: plugin runtime, multi-node transcoding,
DVR / recording of any kind, public sign-up, hosting other people's
libraries. (Live TV itself was on this list until 2026-11-29. D42
brought it into scope as watch-live only, Phase 13, and kept DVR,
recording and timeshift storage out.)
