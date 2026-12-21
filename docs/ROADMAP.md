# Parlour — roadmap

## Phase 0 — Skeleton (this setup)
Repo organised: docs, Rust workspace with crate stubs, web app
placeholder, client folders, Docker, CI. Everything compiles;
nothing plays yet.

## Phase 1 — Direct-play MVP
Server + config + Postgres schema; users/profiles/invite-only
auth; libraries and scanner; ffprobe ingest incl. subtitle index;
web UI (browse, search, item pages); direct play and remux with
Range/HLS; per-profile watch state; Emby watched-state importer.

## Phase 2 — Transcoding + adaptive streaming
Playback decision engine (with reasons in the UI); hardware
backends NVENC/QSV/VAAPI/software with startup probing; HDR->SDR
tone mapping; subtitle extraction/WebVTT and burn-in path;
an uplink budget shared across remote streams, with no quality
controls (D46, which retires the per-user remote cap);
concurrent-transcode limits.
Plus (2026-11-11): Netflix-style ABR — a 5-rung H.264 HLS
ladder, one multi-output FFmpeg per session, a ~120 s
transcode-ahead window, and a filesystem segment cache
(no Redis — see DECISIONS D9). The web player is the ABR
test vehicle.

## Phase 3 — Android (phone first, TV flavour later)
Kotlin/Media3 app: phone first; the TV build is a flavour of
the same app, gated on verifying the TV's OS (Amazon lists
the owner's Ember TV as Fire OS 8, not Vega). Multi-address
server entries (LAN -> Tailscale -> public); native picture
subtitle rendering. Sideload first, Amazon Appstore after.
A Vega/Kepler TV app is a separate parked track.
(2026-12-12, D56: the phone apps become one Kotlin Multiplatform
app with shared Compose Multiplatform screens, behind a two-week
spike, so Phases 3 and 6 are one phase. The TV build stays an
Android flavour. D49 puts the mobile app after Phase 2's streaming
stages.)

## Phase 4 — Recommendations, requests and integrations
Content-based recommendations + TMDB discovery (no
collaborative filtering at household scale); Sonarr/Radarr,
qBittorrent; in-Parlour requests with approval/quotas and
status (Prowlarr is never called for requests — it feeds
indexers to the *arr apps); optional in-binary Discord bot.
Retires the separate request pipeline when it covers it.

## Phase 5 — Compatibility APIs (only if still wanted)
Jellyfin API surface, then Audiobookshelf surface, as translation
layers over the same catalog. (2026-11-23: native audiobooks are
now Phase 10, so the Audiobookshelf surface is no longer the
audiobook plan; whether it is built at all is the open D26.
2026-11-24: D26 — it is never built; Phase 5 is the Jellyfin
surface only.)

## Phase 6 — iOS
Swift/AVPlayer app (HLS-only, which the Phase 2 ladder
already serves). Deliberately last.
(2026-12-12, D56: folded into Phase 3's Kotlin Multiplatform app;
AVPlayer stays the iOS player behind the shared screens.)
The [first iOS host](../clients/README.md#ios-s1) signs in and reads Home.
Playback is still in the separate [KMP0 prototype](../clients/spike/README.md);
the final screen choice awaits device accessibility and performance checks.

## Phase 7 — Web UI parity (Emby-style)
Sidebar shell and grouped IA; server Dashboard with info
card, notices and Alerts; Now Playing session cards with
explained stream decisions; Activity feed; admin as a
section tree instead of tabs; per-user preferences split by
topic; account self-service incl. username change.
Spec: `docs/WEBUI-EMBY-NOTES.md`. Presentation-led; does not
wait on Phase 2.

## Phase 8 — Import/export & sidecar metadata
Versioned export bundle for the whole server (users/logins,
profiles, libraries, catalog metadata, watch history,
segments) with dry-run, idempotent import; per-item
`.parlour.json` sidecars stored with the media files so
metadata travels with them; nightly export backups.

## Phase 9 — Segments, skip & autoplay
Per-episode intro/credits records; detection from chapters,
heuristics, then audio-fingerprint correlation across a
season; Skip Intro/Credits in the player (per-profile
button/auto/off); next-episode autoplay behind a countdown
card on the existing playback reporting.

**Owner's priority note (2026-11-11):** Phases 7–9 are the
tracks the owner wants worked next, alongside the Phase 1
operational cutover; their numbers are labels, not a queue
order relative to Phases 2–6.

## Phase 10 — Native audiobooks
Audiobooks as a first-class library in Parlour's own catalog
instead of leaning on Audiobookshelf-compat: a scanner for audio
folders (books, ordered tracks, chapters, tag metadata and folder
covers), per-profile listening progress (position, finished,
last listened), a native `/api/v1/audiobooks` API with Range
streaming and progress sync, and a book page with a player in
the web UI. Metadata providers, series, the ABS importer and
Continue-listening follow the owner's calls D26–D30.
(2026-11-24: decided — mirror Audiobookshelf's catalog,
progress and metadata behaviour; no ABS importer.)
Spec: `docs/AUDIOBOOKS-PODCASTS.md`.

## Phase 11 — Podcasts
The server manages RSS feeds in its own interface, fetches new
episodes on the Postgres job queue, and stores or links episode
audio per the owner's retention call. Clients (iOS, Fire Stick,
tablet, web) sync subscriptions and progress from the server and
never fetch feeds themselves. Ownership, download and retention
policy are open (D31, D32). (2026-11-24: decided — mirror
Audiobookshelf: podcasts are an admin-managed library, the server
downloads episodes, per-show retention.)
(2026-12-12: Podcasting 2.0 is decided in this order: namespace
parsing and storage, transcripts and search, funding links, then
payments with the mobile app (D51–D55). The tasks are in TODO.md,
Phase 11, "Podcasting 2.0".)

## Phase 12 — Audio clients: sync contract
API design for the native audio clients: the iOS audiobook
experience modelled on the Audiobookshelf client and the podcast
experience on Overcast (behaviour only, clean-room). Device tokens
for native apps, one cursor-based sync endpoint, listening
sessions, and offline download manifests if offline is wanted
(D33–D35). The client code itself belongs to Phases 3 and 6; app
shape and order is D34. (2026-11-24: Parlour's own web + mobile
apps, offline downloads in, sync what Audiobookshelf syncs; UI
spec `docs/UI-AUDIO-REFERENCE.md`.)

**Owner's note (2026-11-23):** the owner added Phases 10–12 and
asked for Phase 10's first slice (AB1–AB5) to be built along with
the plan. Podcasts and the client contract are plan only for now.
(2026-11-26: Phase 11 has started — POD1's schema, POD2's feed
checks and POD3's episode downloads and retention are built.)

## Phase 13 — Live TV (watch-live only)
Live TV inside Parlour, as decided in D42 (2026-11-29), which
reversed the earlier non-goal:
- native M3U playlist import and refresh, with channel management
  comparable to Dispatcharr;
- optional channel selection;
- an XMLTV guide matched to channels, and a guide in the web UI;
- HDHomeRun and Dispatcharr as optional extra inputs.

**No DVR**: there is no recording and no timeshift storage, because
the indexers acquire anything worth keeping. Sources are
admin-configured, with nothing auto-discovered or auto-enabled.
Phase 13 sits after Phase 12 and before the full review pass. The iOS
deployment gate doesn't block it. The plan is done (LTV0,
2026-11-30). The owner decided refresh behaviour (D43: per source,
daily by default) and the playback path (D44: a server-side proxied
remux) on 2026-12-01. LTV1's schema, LTV2's M3U parser, LTV3's
source refresh, LTV4's channel management, LTV5's XMLTV guide,
LTV6's live playback (server side), LTV7's web pages (channels,
guide and the live player) and LTV8's optional inputs (HDHomeRun
tuners by address, and the Dispatcharr preset) are built. LTV9's
admin guide and API contract is `docs/LIVE-TV.md`. LTV10 (internet
radio: FM stations as audio-only live sources, added 2026-12-02) is a
`radio` library kind on the same tables and runner, with stations by
address, from radio-browser.info or from M3U playlists, each
profile's own favourites, and "now playing" from the stream's ICY
title (`docs/LIVE-TV.md` Part 3). What remains is the review/fix loop
and private testing on Sullivan through Princess over Tailscale. Steps: TODO.md,
Phase 13.

## Next, in order (decided 2026-12-12, D49)

1. Phase 2's streaming Stages 0 and A, which need no GPU (H3, the
   trusted proxy, the remux fixes, audio-only transcode,
   device-reported capabilities, hls.js recovery). Both are done
   (2026-12-12).
   - Stage 0 (H3 and the trusted proxy) was T18 and T19.
   - Stage A was the remux fixes (T20), the cache budget (T21), the
     audio-only transcode (T22), device-reported capabilities (T23),
     and hls.js recovery and QoE (T24).
2. Stage B: software transcoding on the segment model. Three of its
   tasks are done (2026-12-13): the new image (T25: Debian 13, FFmpeg
   7.1 and the GPU drivers, D66), T1's software part, the test of
   what can encode here (D67), and the ladder table (T10, D68).
   - A review of the work so far (`docs/REVIEW-2026-12-13.md`, the
     same day) found it sound. It fixed two small things, and wrote
     out the rest of Stage B in TODO.md.
   - T29 is done (2026-12-14, D70). The scan records each video's
     bit depth, Dolby Vision record, frame rate and rotation, and
     probes the catalog's files once more for them. The plan asks
     for 10-bit decoding by the depth, and Dolby Vision profile 5
     needs a client that shows Dolby Vision. Probes have a time
     limit (R8).
   - T30 is done (2026-12-14, D71). A remux or audio copy whose
     FFmpeg makes no progress for 2 minutes is stopped and fails,
     saying why, and its slot goes to the next one waiting (R1).
   - T2 is done (2026-12-14, D72). The plan names the video
     transcode a file needs (the ladder cut to two rungs for the CPU)
     or what stops it, and the profile's language picks the sound
     (review M1). The server still refuses video transcodes until T3.
   - Next, in order:
     - T3: software transcoding at 1–2 rungs;
     - T13: the segment cache;
     - T12: the ahead window.
3. Stages C and D: NVENC first, then the other GPUs, admission
   control and the full ladder.
4. Phase 4's recommendations (D50), and the mobile app (Phase 3 as
   D56 reshapes it).

Podcasting 2.0 has its own order (D51) and no place yet among the
streaming stages. Neither have the 2026-12-11 review's open findings,
which TODO.md gathers under "Open review findings". See
`docs/STREAMING.md` §6 and TODO.md, Phase 2, "Build order".

## Growth after that
New library types (ebooks, music) as catalog + metadata
additions; new hardware as a `HwBackend`;
new clients against `/api/v1`. See `ARCHITECTURE.md` §11.
