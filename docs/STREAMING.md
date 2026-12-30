# Adaptive streaming and transcoding: review and build plan (2026-12-12)

Phase 2 of `docs/ROADMAP.md`: the "Netflix-style" adaptive streaming
of D8 and the segment cache of D9, plus the transcoding backends
under them. Base: `18259e9` on main. Every claim about the code cites
a file and line at that commit. Anything this document proposes is a
**proposal** until it is recorded in DECISIONS.md.

**Decided 2026-12-12:** the owner answered §7's questions. Those
answers are D46–D49 in DECISIONS.md, with D58–D60 from the same
round:
- no quality controls anywhere, and an uplink budget (D46);
- the Debian 13 image (D47);
- NVENC first (D48);
- this document's build order (D49);
- the cache budget (D58);
- the trusted-proxy list (D59);
- device-reported capabilities (D60).

The tasks are in TODO.md, Phase 2, "Build order".

## 1. Verdict at `18259e9`

**The Netflix-style buffering system is designed in detail but not
built.** D8 (ABR ladder), D9 (filesystem segment cache), Phase 2
tasks T1–T17 and Milestone 2.1 (`TODO.md:347-442`) are all
unchecked, and the code agrees: there is no video transcoding of any
kind, software or hardware.

What runs today is Phase 1's path:

- direct play;
- or a stream-copy remux into a single-rendition fMP4 HLS playlist;
  *since T22, the sound is converted to AAC in it when the browser
  can't decode it (S-2);*
- played in the browser by hls.js on its default settings.

The design itself is sound. It needs five corrections (§4) and some
robustness additions (§5) before it is built. The safe build order
(§6) starts with fixes that need no GPU at all.

## 2. What exists today (verified)

**Stage B, T3 (D74).** When the browser needs a video conversion,
the software backend serves one or two H.264 variants and shared AAC
from one FFmpeg process. The master appears when the first requested
segment is ready. Every media playlist already lists the whole film.
A seek can start another run at the requested segment without changing
the player's init or losing earlier segments. HDR conversion, GPU
backends and sharing across sessions are still ahead.

*A snapshot at `18259e9`, as the header says, with italic notes on
what was built since. Its line references are at that commit; T20–T24
moved most of them (REVIEW-2026-12-13 R11).*

- **The decision engine never plans a transcode.** `decide()`
  returns DirectPlay or Remux only (`crates/playback/src/lib.rs:109-159`).
  *Since T22 it plans one, for the sound alone (S-2).*
- **A codec the client can't decode still gets a remux.**
  `CodecUnsupported` → Remux (`lib.rs:135-142`). The server serves
  every Remux as the HLS remux (`crates/server/src/playback.rs:991-996`),
  and the remux is `-c copy` (`playback.rs:1361-1400`). See S-2.
  *Fixed by T22.*
- **The remux output is a single rendition.**
  - fMP4 HLS with 6 s segments.
  - The video plus the first audio track only (`playback.rs:1372-1375`).
  - The playlist is written by FFmpeg as `vod`, so it exists only
    once the whole copy has finished (`:1387-1388`). That's
    REVIEW-2026-12-11 H1. *Since T20 it's an event playlist, served
    as it grows.*
- **There's no ABR anywhere in the video path.**
  - No master playlist, no variants and no ladder. The only
    `EXT-X-STREAM-INF` matches in the code are the Live TV M3U
    parser and a radio test
    (`crates/catalog/src/livetv_m3u.rs:262`, `crates/catalog/src/radio.rs:878`).
    *Since T10 (D68) the ladder's table and plan are in
    `parlour_core::ladder`. T3 plays the CPU subset.*
  - The VOD player builds `new Hls()` with defaults and no error
    handler (`web/src/routes/watch/[id]/+page.svelte:450-452`).
    *Since T20 the player shows its errors, and uses hls.js wherever
    the browser has MSE (D61); hls.js recovery is T24's.* The
    live player does configure hls.js and handle fatal errors
    (`web/src/routes/watch/live/[id]/+page.svelte:178-185`).
- **The transcode crate is a placeholder.**
  - `crates/transcode/src/lib.rs` is 57 lines.
  - Its `BackendKind` enum names NVENC, QuickSync, VAAPI, AMF,
    VideoToolbox and Software.
  - Its `HwBackend` trait (`probe`, `build_args`) has no
    implementation.
  - The server doesn't depend on the crate
    (`crates/server/Cargo.toml:14-20`).
  - *Since T1's software part (D67), the crate tests FFmpeg and has
    a software backend. The server depends on it, and runs the test
    at start and when an admin asks. T3 uses the passing encoder.*
- **The only encode Parlour runs is audio.** AB10's AAC copy covers
  audiobook tracks and podcast episodes, and "a video file's sound is
  never converted this way" (`crates/server/tests/transcode_fallback_flow.rs`,
  header).
- **A quality control exists, but it does nothing.** *Removed
  2026-12-12 (D46): the box, the plan input and the warning went in
  PR #84, with T19 and T20. The stored column waits for T6.*
  - Settings → Playback has a free-text "Remote bitrate cap, kbps"
    field (`web/src/routes/settings/playback/+page.svelte:61-62`),
    stored as `profiles.remote_bitrate_cap_kbps`.
  - The web always tells the server it is on the LAN
    (`watch/[id]/+page.svelte:332`, `:557`), so the cap never
    applies.
  - When it would apply, the server only adds a warning
    (`playback.rs:1039-1045`).
- **The image carries no GPU plumbing.** *Fixed 2026-12-13 by T25*
  (D66): the image is Debian 13, with FFmpeg 7.1, Intel's and Mesa's
  VA-API drivers, Intel's oneVPL runtime and `vainfo`. A GPU is
  opt-in per vendor in compose. What follows is the state before.
  - The runtime image is `debian:bookworm-slim` plus Debian's
    `ffmpeg` package, installed with `--no-install-recommends`
    (`Dockerfile`). Debian 12 ships FFmpeg 5.1.
  - `--no-install-recommends` also skips the VA-API drivers that
    libva recommends. No Intel or AMD driver
    (`intel-media-va-driver`, `mesa-va-drivers`) and no oneVPL
    runtime is in the image.
  - GPU passthrough is only a commented hint in `docker-compose.yml:73-76`.
  - Which hardware encoders that FFmpeg build exposes inside the
    container wasn't checked (no Docker here). On the host, these
    two commands show it:
    - `ffmpeg -hide_banner -encoders | grep -E 'nvenc|qsv|vaapi|amf'`
    - `ffmpeg -hide_banner -hwaccels`

## 3. Hardware and software support

Software (T3), NVIDIA (T26, D77), VA-API (T26, D79) and Quick Sync
(T26, D80) are built; AMF isn't. NVIDIA makes HEVC too (D191). Of the
GPU paths only NVIDIA's H.264 settings have run on a card
([checks](HARDWARE-CHECKS.md)). Each row lists what a working backend
needs. Preference order stays NVENC → QSV → VAAPI → software
(`docs/ARCHITECTURE.md:120-121`), behind real startup probes (T1).

| Path | Encoders | Decode | Scale / tone map / burn-in | What a Linux container needs |
|---|---|---|---|---|
| **Software** | `libx264` (v1 ladder); `libx265` and `libsvtav1` for later ladders | FFmpeg's own decoders | `scale`, `zscale`+`tonemap`, `overlay` | Nothing beyond FFmpeg |
| **NVIDIA** | `h264_nvenc`, `hevc_nvenc` | NVDEC (`-hwaccel cuda -hwaccel_output_format cuda`) | `scale_cuda`, `overlay_cuda`; tone map via `libplacebo` (Vulkan) or `tonemap_opencl` | NVIDIA Container Toolkit; `NVIDIA_DRIVER_CAPABILITIES` with `video,compute,utility` (+`graphics` for Vulkan) |
| **Intel Quick Sync** | `h264_qsv`, `hevc_qsv`; or `h264_vaapi`, `hevc_vaapi` | `-hwaccel qsv` or `-hwaccel vaapi` | `vpp_qsv`; `scale_vaapi`, `tonemap_vaapi` | `/dev/dri` plus the render group; `intel-media-va-driver-non-free`; oneVPL runtime for QSV |
| **AMD** | `h264_vaapi`, `hevc_vaapi` on Linux; `h264_amf` on Windows | `-hwaccel vaapi` | `scale_vaapi`; tone map via `libplacebo` or `tonemap_opencl` | `/dev/dri` plus the render group; `mesa-va-drivers` (+`mesa-vulkan-drivers` for libplacebo) |
| **Apple VideoToolbox** | `h264_videotoolbox` | VideoToolbox | — | macOS hosts only; not for the Docker deploy. Keep the enum; no work planned |

Notes:

- **NVENC session cap.** On GeForce cards the NVENC application note
  now gives 12 concurrent encode sessions per system ([NVIDIA NVENC
  Application Note](https://docs.nvidia.com/video-technologies/video-codec-sdk/13.0/nvenc-application-note/)).
  vMix reports the step from 8 to 12 arriving with driver 591.44 in
  December 2025 ([vMix](https://blog.vmix.com/?p=4331)). D8's "12
  sessions per system" holds, but only on a current driver; older
  drivers allow 8 or 5. T11's rule stays right: probe the real
  budget rather than trust a constant. Professional cards aren't
  capped this way.
- **Intel.** QSV through oneVPL (needed for Arc and recent iGPUs)
  arrived in FFmpeg 6.0. Debian 12's FFmpeg 5.1 has only the older
  Media SDK path. VAAPI through the iHD driver covers most
  generations and is the sturdier first Intel path. Since T25 the
  image's FFmpeg 7.1 has oneVPL, but Debian 13 has no Media SDK, so
  QSV there needs Tiger Lake or newer. Older chips get VAAPI only
  (D66).
- **AMD on Linux.** VAAPI (Mesa) is the practical path. AMF on Linux
  needs AMD's proprietary runtime, so AMF is only worth building if
  a Windows host appears.
- **Mixed pipelines must work.** Hardware decode with software
  encode, and software decode with hardware encode, both happen in
  practice: a codec the GPU can't decode, or a filter only the CPU
  has. Picture-subtitle burn-in on a GPU pipeline either uses the
  vendor overlay filter or downloads frames for a CPU `overlay`.
- **Tone mapping (T4, D88).** Built: the probe tests `libplacebo` on
  its own Vulkan device, then `zscale` + `tonemap` (`mobius`) on the
  CPU, and the first that passes maps HDR10, HLG and Dolby Vision
  over either to SDR BT.709, at the largest size sent and before the
  split, with the card's decoder off. Beside VA-API or QSV the graph uses zscale. The
  cards' own filters (`tonemap_cuda`, `tonemap_opencl`,
  `tonemap_vaapi`) in the table above aren't used yet: each needs a
  card to test on (R4). Dolby Vision profile 5 stays refused.

## 4. Issues

Severity is for a single-household install like sullivan.

- **S-1 (High, carried: REVIEW-2026-12-11 H1, H2, M4). The remux path
  everything builds on is fragile.** *Mostly fixed 2026-12-12 by
  T20 and T21* (ARCHITECTURE §4). The first play starts from the
  first segments, and a broken file runs FFmpeg once per change and
  says so. A changed file is remuxed again, at most three remuxes
  run at once, and HEVC is tagged `hvc1`. Since T21 the cache keeps
  to a size budget and a free-space floor, and the copies of removed
  files are deleted. Still open: `hvc1` is untested on Safari.
  - A large file's first play can fail silently.
  - A broken file restarts FFmpeg on every poll.
  - The remux cache is unbounded and never invalidated.
  - HEVC isn't tagged `hvc1`.
  - All four were still open on main when this review was written.
- **S-2 (High, new). "Codec unsupported" is answered with a stream
  copy, which can't fix it.** *Fixed 2026-12-12 by T22* (D63,
  ARCHITECTURE §4).
  - A sound the browser can't decode is converted to stereo AAC
    while the video is copied, in a remux of its own.
  - A video it can't decode is refused at once, in plain words,
    until Stage B can transcode video.
  - In headless Chromium with hls.js, a copy of a DTS 5.1 file
    didn't play: one try stalled for the probe's whole minute, and
    in another the page closed. The same file with its sound
    converted played with sound.

  The review's findings:
  - The web table has no DTS or TrueHD audio and no MPEG-2 or VC-1
    video (`crates/playback/src/lib.rs:49-55`). Those are common in
    Blu-ray and DVD rips.
  - Such a file is still sent to the remux (`lib.rs:135-142`,
    `playback.rs:991-996`). `-c copy` carries the same codec into
    the HLS output, so the browser still can't decode it.
  - The VOD player has no error handler (S-1), so the user sees a
    dead player, or video with no sound. Which of the two depends on
    the browser; that wasn't tested here.
  - **Fix, no GPU needed:** when only the audio fails, remux with
    `-c:v copy -c:a aac`. Audio encoding is cheap on any CPU. When
    the video fails, refuse with a plain message until a video
    transcoder exists.
- **S-3 (Medium, carried: REVIEW-2026-12-11 M3). The web capability
  table is static and optimistic.** *Fixed 2026-12-12 by T23* (D60,
  D64, ARCHITECTURE §4, "What a device reports").
  - The web player tests its browser (Media Source Extensions,
    MediaCapabilities) and sends what it plays with playback-info.
    The plan is made from that.
  - In headless Chromium, AC-3 and E-AC-3 sound is now converted,
    and HEVC video refused with a plain message. The table sent both
    on unchanged, as the file or in a copy, which that browser can't
    decode.
  - HDR10 and Dolby Vision video needs 10-bit decoding. Since T29,
    so does any video of more than 8 bits, as the scan records.
  - The table stays as the fallback for a client that sends nothing.

  The review's finding: the table lists AC-3, E-AC-3 and HEVC as
  playable for every browser. The real fix is client-reported
  capabilities (`MediaSource.isTypeSupported`, `MediaCapabilities`),
  which DN-12 asked about and D60 decides.
- **S-4 (Medium, carried: REVIEW-2026-12-11 M5, M9). The server can't
  tell remote from LAN.** *Fixed 2026-12-12 by T19 (D59),* once
  `PARLOUR_TRUSTED_PROXIES` names the reverse proxy: the server works
  out the network from the client's address and ignores `network=`
  (ARCHITECTURE §3).
  - The web hard-codes `network=lan`.
  - Behind the reverse proxy every peer address is the proxy's.
  - Any server-side cap in the ABR design depends on remote
    detection (§5 item 3), so it waits on the trusted-proxy setting
    (DN-11, decided as D59).
- **S-5 (Medium, new). The image can't do hardware work yet.**
  *Fixed 2026-12-13 by T25* (D66), the first way, which D47 chose.
  Compose has an override file per vendor rather than a profile: a
  profile can't add a device to a service.

  §2 covers the missing drivers, the old FFmpeg and the commented
  passthrough. Two ways to fix it:
  - **Base the runtime on a release whose FFmpeg has oneVPL and
    current filters,** for example Debian 13's FFmpeg 7.1. Add the
    VA drivers and the oneVPL runtime, plus `vainfo` for checks.
  - **Ship a static GPL FFmpeg build.**

  Either way, add compose profiles for NVIDIA, Intel and AMD.
- **S-6 (Medium, design). Gaps in T3, T12 and T13.**
  1. **The lock is finer than the process.** T13 single-flights per
     (file, rendition), but T3 runs one multi-output process for the
     whole ladder. The lock must match the process: (file, ladder
     spec, start segment). Otherwise a second viewer can start a
     second full ladder.
  2. **The full VOD playlist isn't specified.**
     - Seeking anywhere, and AVPlayer, need a complete VOD playlist
       synthesised from the duration.
     - Keyframes must be forced at fixed boundaries
       (`-force_key_frames "expr:gte(t,n_forced*2)"`, 6 s segments).
     - FFmpeg is restarted at the requested segment with a matching
       start number and timestamps.
     - T3 says "seek = restart FFmpeg" but not the rest.
       REVIEW-2026-12-11 §7.4 has the list.
  3. **Pausing holds GPU sessions.** T12 allows "pause". A
     SIGSTOP-paused FFmpeg still holds its NVENC sessions, so under
     the session cap prefer kill-and-resume at a segment boundary.
  4. **Software can't run the full ladder.** A 5-rung 1080p
     `libx264` ladder is unlikely to run in real time on a home
     server CPU (not measured here). Admission control (T11) must
     give the software backend fewer rungs, and measure rather than
     assume (§5 item 2). *Built 2026-12-16 (T11, D81): a timed encode
     measures each backend without a session cap, and a session gets
     only the rungs that fit. An NVIDIA card runs all five since
     2026-12-29 (D191).*
  5. **The two start-time targets disagree.** T7 says under 5 s;
     Milestone 2.1's done-when says about 1 s. With 6 s segments, a
     cold JIT start must encode the first segment before playback.
     About 1 s is reachable from the cache or a pre-warm (§5 item
     4). Make the targets about 1 s warm and under 5 s cold.
- **S-7 (Low, design). T15's cellular start estimate needs a
  connection type.** Safari and Firefox don't expose the Network
  Information API. Seed the start rung from the last measured
  bandwidth instead, stored per device (§5 item 11). *Done
  2026-12-12 (T24, D65):* the newest bandwidth the same device
  measured on the same kind of network.
  - Playback-info gives it as `last_bandwidth_kbps`.
  - The device is the sign-in or device token, and the kind of
    network is the server's call (T19).
- **S-8 (answered: D46).** D8 kept one user control, the
  per-profile remote bitrate cap, and the settings page shows it. The
  owner wants no quality options at all. D46 removes the cap and puts
  the uplink budget (§5 item 3) in its place. *The box, the plan input
  and the warning went 2026-12-12 (PR #84). T6 dropped the column.*

## 5. Making it robust (no quality picker anywhere)

Quality is chosen automatically, from the measured network, the
device and the server's own load. Nothing here adds a menu.

**Server:**

1. **Fallback chain per session**, with the reason shown in Now
   Playing:
   - NVENC → VAAPI or QSV → software.
   - It includes failover on spawn errors, such as hitting the NVENC
     session cap.
   - *Built 2026-12-15 (T27, D78): a run that fails before its first
     segment moves its unserved viewers to the next backend's ladder
     at the same segment. Three sessions failed in a row put a backend
     aside until the next test.*
2. **Encoder speed watchdog (T27, D83).**
   - After 20 s of FFmpeg `-progress` samples below 1.1×, drop the
     top rung at the next complete segment. At one rung Now Playing
     warns instead. A removed rendition returns HTTP 410 so hls.js
     can load the smaller master under the same session URL.
   - After two segment durations (12 s) without a complete segment,
     restart at the first missing segment. Retry once there, then
     use normal failure handling even if FFmpeg still reports progress.
   - *The stall half, for the cached copies (remuxes and audio
     copies), is T30, built 2026-12-14 (D71) for REVIEW-2026-12-13
     R1. A copy with no progress for 2 minutes is stopped and fails,
     and its slot is freed. T30's progress reader
     (`parlour_transcode::ffmpeg`) is the one this watchdog reads.*
3. **An uplink budget, shared fairly (T6, D82).**
   Server → Streaming sets a total in kb/s (blank means unlimited).
   The hint uses the highest off-LAN QoE sample, not a speed test.
   Each plan and master request divides the total among active remote
   videos. A copy above its share needs a video encode. Each master
   starts at the highest fitting peak, including sound, or returns
   503 if none fits. A player keeping its master or file does not
   change until it asks again. This is not traffic shaping.
   - The home upload link is the real limit; Netflix has a CDN and
     Parlour doesn't.
   - This replaces the per-user cap (D46), and needs S-4 fixed first
     (done: T19).
   - By default Tailscale counts too. An admin can exempt the whole
     tailnet because a device at home that reaches
     Parlour over Tailscale also has a tailnet address. So counting
     every tailnet session as remote would charge that device to the
     budget too, and the address alone can't tell the two apart
     (ARCHITECTURE §3).
4. **Pre-warm, within the GPU budget:**
   - the first segments of the Next Up episode when the credits
     marker starts (autoplay, D23);
   - the resume point of Continue Watching items, overnight;
   - a speculative start when an item page opens, cancelled after a
     short time.
5. **One cache manager.** T13's index (LRU, pinning, single-flight)
   for ABR segments, the remux output, AB10's audio copies and
   extracted subtitles, under one size budget (DN-10, decided as
   D58: 50 GB by default, plus eviction below 10% free space).
   - *Built 2026-12-12 (T21, D62)* for the remux output, the audio
     copies and the extracted subtitles. Its index, `cache_entries`,
     is where T13's segments go.
   - *Built 2026-12-14 (T13, D75)* for converted ladders: kept, shared
     between viewers, resumed at the first missing segment, expired
     after 7 days unfinished, and claimed by every job that writes
     (R5).
6. **HTTP behaviour:**
   - immutable `Cache-Control` on segments, whose key includes the
     source stamp;
   - `no-cache` on playlists (the remux's has it since T20);
   - `Range` on segments.
   - *Done 2026-12-14 (T13, D75):* ladder segments stream from disk
     with `Range` and an immutable, `private` `Cache-Control`. Remux
     segments stream with `Range` (R7), without the immutable header,
     as a remux made again reuses their names.
7. **Clean shutdown** (REVIEW-2026-12-11 H3), so a deploy doesn't
   orphan FFmpeg. Reap sessions whose client heartbeat stops.
   - *Shutdown done 2026-12-12 (T18):* SIGTERM, a 5 s grace for open
     requests, `init: true`, and running jobs failed at boot
     (ARCHITECTURE.md §1). Reaping sessions whose heartbeat stops is
     T12's, in Stage B.
   - *Done 2026-12-14 (T3, T12, D74, D76):* a transcode session with
     no request for 120 s ends. A run stops once 20 segments past
     what its viewers asked for, and restarts at the first missing
     segment when a viewer has fewer than 10 made ahead. A video remux
     nobody asks about for 10 minutes is stopped, and its folder
     deleted, when another waits for its slot.
8. **Capped-quality rate control:** constrained VBR or capped CRF,
   for example `-crf 23 -maxrate R -bufsize 2R` on x264 and `-cq`
   with `-maxrate` on NVENC.
   - Easy content then uses fewer bits than the rung allows: a cheap
     cousin of per-title encoding.
   - The cap keeps each variant's `BANDWIDTH` honest.
   - *T3 uses the x264 recipe above, forcing IDRs every two seconds
     and cutting fMP4 every six. `AVERAGE-BANDWIDTH` estimates 75%
     of the picture cap plus sound. Two CPU jobs may run, with a
     60 s stall watchdog and 120 s idle expiry. See D74.*
9. **Audio:** a shared AAC stereo track (T10), plus an optional 5.1
   rendition for clients that report support. *T10 (D68): AAC-LC,
   48 kHz, 128 kb/s.*

**Client** (the web first; Media3 and AVPlayer do ABR natively):

10. **T15's hls.js profile**, plus:
    - `capLevelToPlayerSize` and `capLevelOnFPSDrop`;
    - a recovery ladder: `startLoad` → `recoverMediaError` →
      `swapAudioCodec` → reload the session from the current
      position → a plain message.

    *Done 2026-12-12 (T24, D65)*; T15's buffer profile (90 s ahead,
    250 MB, 30 s behind) followed 2026-12-16 (D85). hls.js is pinned to 1.7.4. On
    a one-rung stream it loads a failed segment again for 31 s by
    itself, so the ladder starts only after that. A refused request
    (a 4xx) goes straight to the reload.

    *Since 2026-12-28 (R25-87):* a film the server still prepares has
    a playlist that grows, which hls.js takes for live TV. There it
    leaves out a segment it can't load, and never gives up. The player
    has it ask for the same segment again, as often as on any other
    film, and then climbs the same ladder.
11. **Seed the start rung** from the last session's measured
    bandwidth (stored per device), and from `navigator.connection`
    where it exists. *Done 2026-12-12 (T24, D65):* per device and
    kind of network (S-7). With one rung, nothing changes on screen
    until T3 plays T10's ladder.
12. **QoE report** with the stopped report:
    - startup time;
    - rebuffer count and duration;
    - rung switches;
    - dropped frames;
    - average bitrate.

    An admin view shows it. It stays on the server.

    *Done 2026-12-12 (T24, D65)*, with the played time, the
    bandwidth, the recoveries and the error, in `playback_qoe`.
    - Server → Sessions shows it under "Playback quality", and keeps
      it for 90 days.
    - The stopped report now also goes out when the tab closes.
13. **Client-reported capabilities** (codecs, profiles, HDR via
    `MediaCapabilities`) instead of static tables (DN-12, decided as
    D60). *Done 2026-12-12: T23 (D64).* *Since 2026-12-14 (T29,
    D70)* the scan records each video's bit depth and Dolby Vision
    record, and the plan reads them:
    - video of more than 8 bits needs its codec in the report's
      `ten_bit`, SDR 10-bit H.264 included;
    - Dolby Vision profile 5, which has no base layer other screens
      show, needs `dolby_vision` in its `hdr`. A client that sends no
      report is refused it.
    - Files already in the catalog are probed again once, at their
      library's next scan.
14. **Trickplay thumbnails** for scrubbing, made by a background job.
    Built (T28, D90): keyframe sheets in T14's window, shown by the web
    player's scrub bar.

## 6. Build order (decided: D49)

Each stage is shippable on its own and leaves production better.

| Stage | Contents | Needs a GPU? | TODO items |
|---|---|---|---|
| 0 | Clean shutdown and job reset (H3, done: T18); trusted-proxy setting (D59, done: T19) | No | review H3, M9 |
| A | Fix the remux path (H1, M4 and H2, done: T20 and T21); audio-only transcode (S-2, done: T22); client-reported capabilities (D60, done: T23); hls.js recovery and QoE logging (done: T24) | No | part of T2, T15 |
| B | The new FFmpeg image, backend probing and the ladder table (done: T25, T1's software part and T10); bit depth, Dolby Vision profile, frame rate and rotation in the scan; a stall watchdog for cached copies (done: T30, REVIEW-2026-12-13 R1); decision engine v2 (done: T2); software transcode with 1–2 rungs; full VOD playlist and seek restarts; segment cache index; ahead window | No | T25, T1, T10, T29, T30, T2, T3 (subset), T13, T12 |
| C | NVENC, then VAAPI (Intel and AMD), then QSV, with T1's hardware tests; admission control; uplink budget; fallback chain and speed watchdog | Yes | T26, T1 (hardware), T11, T6, T27; §5 items 1–3 |
| D | The full 5-rung ladder; the web ABR profile; the truck test; the admin playback dashboard | Yes | T3, T15, T16, T7, T8 |
| E | Pre-transcode and pre-warm; tone mapping; burn-in; the HEVC ladder; trickplay | Yes | T4, T5, T14, T17, T28 |

*2026-12-29 (D191):* an NVIDIA card runs the five rungs, in HEVC for a device
whose chip plays it and in H.264 for any other.

Stage A alone fixes most of what web viewers hit today. Stage B
proves the segment model on any machine before GPU work starts.

D49 adopts Stages 0, A, B, then C and D, with recommendations and the
mobile app after them. D48 orders Stage C's backends: NVENC, then
VAAPI, then QSV. Stage E is not yet placed. T6 in Stage C now means
the uplink budget and transcode limits, with no per-user cap (D46).

## 7. Questions for the owner (answered 2026-12-12)

- **Q-S1.** D8 keeps one control: the per-profile remote bitrate
  cap. Should it be removed, so quality is fully automatic and the
  server's uplink budget (§5 item 3) does the job?
  **Answered (D46):** remove it. No quality controls anywhere, and
  the server shares its upload bandwidth across remote streams.
- **Q-S2.** Which FFmpeg should the image ship?
  - Debian 13's packaged build, plus drivers (recommended:
    distro-maintained, no clean-room question);
  - a static GPL build;
  - Jellyfin's FFmpeg fork. It's media-server tuned, but it's
    Jellyfin's, which raises AGENTS.md's clean-room rule.

  **Answered (D47):** Debian 13 plus drivers.
- **Q-S3.** What GPU and CPU does sullivan have? This sets which
  hardware backend Stage C builds first.
  **Answered (D48):** an NVIDIA GeForce card, so NVENC comes first.
  The CPU wasn't asked, and R6 still owes the exact card and a
  benchmark.
- **Q-S4.** Build order: Stage 0 and A next, before recommendations
  and before the mobile app?
  **Answered (D49):** yes. Stages 0 and A, then software
  transcoding (B), then GPU and the full ladder (C, D). Then
  recommendations and the mobile app.

The same round settled three review questions that this plan uses.
D58: the cache budget, 50 GB by default with a 10% free-space floor
(§5 item 5). D59: the trusted-proxy list (Stage 0). D60:
device-reported capabilities (Stage A, §5 item 13).

## Sources

- [NVIDIA NVENC Application Note (Video Codec SDK 13.0)](https://docs.nvidia.com/video-technologies/video-codec-sdk/13.0/nvenc-application-note/)
- [vMix: NVIDIA GeForce GPUs now support up to 12 NVENC hardware encodes](https://blog.vmix.com/?p=4331)
