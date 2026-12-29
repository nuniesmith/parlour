# Parlour — TODO / working plan

The living checklist. `docs/ROADMAP.md` says *what order* things
happen; this file says *exactly what to build*, part by part.
Check boxes off in the same PR that does the work. Sizes are
T-shirt estimates (S = hours, M = a day or two, L = most of a week)
for one developer with AI assistance, not promises.

## 2026-12-29: what the owner chose next

- [x] V1 (M) Someone's page, from the cast and from search, with their picture (D186).
- [x] V2 (M) A film series as a collection, filled in from TMDB (D187).
- [x] V3 (M) Trailers and extras from the film's own folder (D188).
- [x] V4 (M) Playlists for films and episodes (D189).
- [x] V5 (L) The phone as a remote for what plays on the TV (D190).
- [x] V6 (M) HEVC from Oryx's card, for a sharper picture away from home (D191).
- [x] V7 (S) The first numbered release, with a README that knows about music (D192).
  It is out once the tag `v0.1.0` is pushed.

## 2026-12-25 review queue (the whole repository, at PR #257)

[What was found, and how](docs/REVIEW-2026-12-25.md). Work top-down.

- [x] R25-01 P2 Next up: one tile a show, last watched first (D169).
- [x] R25-02 P3 Quicker lists and deletes in a large library.
- [x] R25-03 P1 Android: keep the screen when a remote connects or the theme changes.
- [x] R25-04 P1 Android: start without the saved sign-ins when their key is gone.
- [x] R25-05 P2 Android: tell the server what the decoder does at 10 bits.
- [x] R25-56 P2 iPhone: HEVC films and surround sound play as they are (D176).
- [x] R25-06 P1 Apps: closing a paused player doesn't send an old place (D173).
- [x] R25-07 P1 iPhone: a profile switch that fails leaves no one's pages behind.
- [x] R25-08 P1 A report is saved for the profile that is playing.
- [x] R25-09 P2 Apps: an unsent newer place counts.
- [x] R25-10 P2 Apps: downloads open while the server answers with errors (D177).
- [x] R25-11 P2 Apps: a damaged list of downloads doesn't lock the profile.
- [x] R25-12 P2 Downloads resume.
- [x] R25-13 P3 Apps: updating a download while it plays.
- [x] R25-57 P1 Apps: a place is on the phone before it is sent.
- [x] R25-58 P1 Apps: a profile switch without an answer mixes nothing.
- [x] R25-59 P1 Apps: a payment stays with who paid it.
- [x] R25-60 P2 Apps: a long pause doesn't end a converted film (D176).
- [x] R25-86 P2 iPhone: a film shows its length the first time too.
- [x] R25-61 P2 Apps: a finished book stays finished.
- [x] R25-62 P3 Apps: one viewing counts once on a slow connection.
- [x] R25-63 P3 A fast clock doesn't lose places (D179).
- [x] R25-64 P3 Apps: the monthly podcast limit outlives a changed date.
- [x] R25-88 P2 Apps: live TV and radio come back with the server (D179).
- [x] R25-14 P1 A cleaned-up copy is made again.
- [x] R25-15 P2 Converted films play to their end (D74).
- [x] R25-16 P2 4K HDR channels keep up (D88).
- [x] R25-17 P3 A channel's dead conversion says so.
- [x] R25-51 P2 A channel that can't be converted doesn't stop films (D78).
- [x] R25-52 P2 Leaving a channel frees its tuner (D174).
- [x] R25-53 P2 Captions inside a large film reach the apps, and don't hold it up on the web.
- [x] R25-54 P2 4K HDR films keep up without a graphics card (D88).
- [x] R25-55 P3 A second viewing resumes (D183).
- [x] R25-18 P1 Likes and playlists survive a corrected tag.
- [x] R25-19 P1 Marks survive a renamed folder.
- [x] R25-20 P2 A replaced file keeps its episode's title.
- [x] R25-21 P2 A file that couldn't be read is read again.
- [x] R25-22 P2 Titles leave with the folder a library drops.
- [x] R25-23 P2 Scans don't miss or undo each other's files.
- [x] R25-24 P2 Albums of one name by two artists stay apart.
- [x] R25-36 P1 A better copy of a film keeps its marks.
- [x] R25-37 P1 A corrected match takes the right age rating.
- [x] R25-38 P2 A show set right by hand stays right.
- [x] R25-39 P2 A refused request doesn't cost a show its titles.
- [x] R25-40 P2 An id in a show's folder is used.
- [x] R25-41 P2 No provider can hold up the scans.
- [x] R25-42 P2 Posters come back by themselves.
- [x] R25-84 P2 Web: a wrong match is set right from the title's page.
- [x] R25-43 P2 Podcasts with one address for every episode (D182).
- [x] R25-44 P2 A book in two folders plays once.
- [x] R25-45 P2 Film scans don't read every file for every film.
- [x] R25-46 P2 Common names are read right.
- [x] R25-47 P2 Channels that share a guide id keep their places (D182).
- [x] R25-48 P3 One bad podcast episode doesn't stop the other shows.
- [x] R25-49 P3 A podcast's address can be changed (D182).
- [x] R25-50 P3 Corrected capitals in a series' name show.
- [x] R25-25 P2 Web: a lost connection is an answer (D178).
- [x] R25-26 P2 Web: a library shows the titles its filter asks for.
- [x] R25-27 P2 Web: media keys follow the film.
- [x] R25-28 P3 Web: search says when it fails, and asks once.
- [x] R25-65 P1 Web: deleting a library says what goes with it.
- [x] R25-66 P2 Web: a place counts as saved once it is.
- [x] R25-67 P2 Web: an invited person can be given a library.
- [x] R25-68 P2 Web: the Emby import shows its own report.
- [x] R25-69 P2 Web: an ended session leads to sign-in (D178).
- [x] R25-70 P2 Web: every Live TV button fits a phone.
- [x] R25-71 P2 Web: Back keeps the filters and the place (D180).
- [x] R25-72 P2 Exports are listed for as long as they exist.
- [x] R25-73 P2 Web: a letter opens a large library at once (D180).
- [x] R25-74 P3 Web: the player's keys leave buttons and the browser alone.
- [x] R25-75 P3 Web: editing a library brings its form into view.
- [x] R25-76 P3 Web: signing out says when it failed.
- [x] R25-77 P3 Web: sessions say where and when.
- [x] R25-78 P3 Web: older listening stays on the page.
- [x] R25-79 P3 Web: an invitation says when it has run out.
- [x] R25-80 P3 Web: a mark that wasn't saved says so.
- [x] R25-85 P3 Web: chosen captions stay on after a lost connection.
- [x] R25-87 P3 Web: a film whose reload got stuck tries again.
- [x] R25-81 P3 Web: an empty list of favourites says what it is.
- [x] R25-82 P3 Web: long names fit a phone.
- [x] R25-83 P3 Web: renaming a playlist works by keyboard.
- [x] R25-90 P3 Web: a letter leads to the same title as in the apps.
- [x] R25-91 P2 Emby import: when and how often things were watched comes along.
- [x] R25-92 P1 Emby import: what was watched here since stays (D184).
- [x] R25-93 P3 Emby import: a film and a show with one number, favourite shows, and clear names.
- [x] R25-94 P2 Continue Watching: one tile a show (D185).
- [x] R25-29 P2 An app's channel address ends with its access.
- [x] R25-30 P2 Guessing PINs and passwords is limited everywhere (D181).
- [x] R25-31 P3 A made-up invitation costs nothing.
- [x] R25-32 P3 Profiles see no hidden names or server paths (D181).
- [x] R25-33 P2 An admin's Stop ends every stream.
- [x] R25-34 P2 A picture can't run a script.
- [x] R25-35 P3 Addresses from an import or the radio directory are checked before they are asked (D181).
- [x] R25-89 P2 A tuner or radio station at home can be added (D181).

## 2026-12-21 review queue (PRs #63–145)

Work top-down. [Acceptance criteria and evidence](docs/REVIEW-2026-12-21.md)
define when to check each item. Device checks stay open after code merges.

- [x] R21-01 P1 Restore the router flow and run it in CI.
- [x] R21-02 P1 Bind import confirmation to the reviewed folder mapping.
- [x] R21-03 P1 Keep canceled iOS playback out of history and recommendations.
- [x] R21-04 P2 Handle admin Stop consistently on native players.
- [x] R21-05 P2 Make Home empty states match visible content.
- [x] R21-06 P2 Correct private testing and distribution instructions.
- [x] R21-07 P2 Test request completion through catalog discovery.
- [x] R21-08 P2 Document and verify [UI/API coverage](docs/UI-API.md).
- [x] R21-09 Add read-only [MCP checks](docs/MCP.md) for a test profile.
- [x] R21-10 Add confirmed MCP playback and scan trials.
- [ ] R21-11 Record private environment and hardware checks. Sullivan's run is [recorded](docs/HARDWARE-CHECKS.md); hardware rows and the two phone checks deferred (D109). Owed: off-peak cache reuse, which needs `PARLOUR_PRETRANSCODE_UTC` on Oryx, or its deferral.
- [ ] R21-12 Record household device results separately by platform.

**Current position (2026-12-29):** Parlour runs daily on the owner's
server, which is Oryx since D139, and since D131 it is open to testers and
contributors.
- **Built:** the server and web UI, transcoding, recommendations, requests,
  import and export, segments, music, audiobooks, podcasts, Live TV and
  radio, and the iOS, Android and Fire TV apps with downloads on the phones.
  Everything the full review found is fixed.
- **Built, but never seen to work on the real thing:** a film converted on
  Oryx's card (T26), and the Android and Fire TV apps (N5, S5).
- **Next to build:** what the device checks and testers turn up. What the owner
  chose on 2026-12-29 (V1 to V7, above) is built.
- **Waiting for the owner:** the cutover week (E4), the device checks
  (R21-11, R21-12), and a trial payment from a real wallet (P2.0-4).

Unchecked boxes below are the open work. The dated notes under each task
are its history.

---

## Decisions (D1–D7 — all decided 2026-11-10)

- [x] **D1 — Ports. DECIDED 2026-11-10:** Parlour uses its own
  ports, not Emby/Jellyfin's — **8585 HTTP** (the one listener;
  web UI + API + streams) and **8586 HTTPS** (reserved for a
  direct-TLS listener if the reverse proxy doesn't terminate it).
  Nothing else on sullivan uses them (checked against its service
  list: 7878/8080/8686/8989/9696/32400/8096).
- [x] **D2 — Public TLS. DECIDED:** a reverse proxy on sullivan
  (Caddy) terminates HTTPS and forwards to Parlour on
  localhost:8585. Cert renewal stays out of the Rust code; the
  8586 direct-TLS reservation stays unused unless this changes.
- [x] **D3 — Names. DECIDED:** `parlour.7gram.xyz` is the
  tailnet/LAN name (7gram names only resolve/work on the
  tailnet). The public route stays IP/DDNS-based straight to
  the sullivan proxy, exactly how the truck reaches Emby today.
- [x] **D4 — Host. DECIDED:** sullivan is the production host —
  the library, Emby, and the *arr stack already live there.
- [x] **D5 — TMDB API key. DECIDED (procedure):** Jordan creates
  a free TMDB account key when Milestone 1.4 starts and puts it
  in the server `.env` — never in the repo. Nothing needed
  before then.
- [x] **D6 — Versions. DECIDED:** bump the declared versions
  before Phase 1 code lands (research note 2026-11-10: axum is
  at 0.8.9, sqlx has a 0.9 line out, and the workspace's sqlx
  0.8 declaration is still unused by any code). Done as task
  F2 in Milestone 1.1.
- [x] **D7 — Sessions. DECIDED:** hand-rolled DB-backed sessions
  (cookie = random token, only its hash stored in the DB). The
  invite flow is custom anyway; one less dependency to trust.
- [x] **D8 — Adaptive streaming, no manual bitrate picker.
  DECIDED 2026-11-11:** remote playback is Netflix-style ABR —
  the server offers an HLS bitrate ladder, the *client* measures
  throughput + buffer and switches rungs per segment, starting
  low and ramping up. No bitrate menu anywhere; the only user
  control is the per-profile remote cap that already exists.
  HLS-only for v1 (iOS AVPlayer has no DASH; a DASH manifest
  over the same CMAF segments is a later add-on, not a
  re-encode). Research: 2026-11-11 ABR report §1.
  *Amended 2026-12-12 by **D46**: the per-profile remote cap goes
  too, so there are no quality controls at all; the server shares
  its upload bandwidth across remote streams by itself.*
- [x] **D9 — No Redis. DECIDED 2026-11-11:** video segments are
  never cached in Redis/Memcached (wrong tool: large immutable
  files; Memcached's default item limit is 1 MB). Segments live
  in a filesystem/SSD cache (T13); jobs and sessions stay in
  Postgres. Revisit Redis only if Parlour ever goes multi-node
  or a measured Postgres bottleneck appears. Research §2.
- [x] **D10 — Recommendations are content-based. DECIDED
  2026-11-11:** no collaborative filtering and no ML in v1
  (2–10 users make CF meaningless). V1 is watch-history affinity
  + catalog content (genres/people/keywords) + TMDB's own
  recommendations/similar edges, scored in SQL, per profile,
  every personalised row labelled with its seed. Research §3.
  *Kept for v1 by **D50** (2026-12-12), which adds thumbs up/down
  and "Not interested" and keeps profiles strictly separate.*
- [x] **D11 — Requests are native, *arr are downstream. DECIDED
  2026-11-11:** the request lifecycle (Seerr-shaped) lives in
  Parlour with Parlour auth/profiles/quotas. Parlour calls
  Sonarr/Radarr directly; it **never calls Prowlarr to place or
  track a request** (Prowlarr has no library/queue — it only
  syncs indexers into the *arr apps; read-only health at most).
  Lidarr is `/api/v1` + MusicBrainz, not `/api/v3`. Research §4.
- [x] **D12 — Client sequence. DECIDED 2026-11-11:** web client
  is the primary ABR test vehicle (including on the TV's
  browser); Android **phone** next; TV native deferred behind
  the OS check (R7) — Amazon's device table lists the owner's
  new Ember Artline TV as Fire OS 8 (Android 11), *not* Vega
  OS, so the TV build is probably the cheap Android TV flavour
  after all; Vega/Kepler is a separate parked track that starts
  only if a Vega device is actually owned. iOS after Android.
  Research §5. **R7 confirmed 2026-11-11: the set runs
  Fire OS 8.1.8.5.**
  *Phone apps: **D56** (2026-12-12) makes them one Kotlin
  Multiplatform app (Phases 3 and 6 become one phase), behind a
  two-week spike; web first and the Fire TV flavour stand.*
- [x] **D13 — Web UI follows Emby's information architecture.
  DECIDED 2026-11-11:** sidebar shell with grouped sections
  (web settings / per-user preferences / server admin tree),
  a server Dashboard with info card, Now Playing session
  cards, Activity and Alerts — the layout the owner already
  knows. Original Parlour implementation and branding
  (clean-room rule applies to UI too: patterns yes, Emby
  code/assets/wording no). Spec: `docs/WEBUI-EMBY-NOTES.md`.
  Explicit non-goals: Premiere/paywall, Live TV, DLNA,
  Camera Upload, Cinema Intros, plugin store.
  *Live TV reversed 2026-11-29 by **D42**: in scope as Phase 13,
  watch-live only (DVR stays out).*
- [x] **D14 — Import/export everything, plus sidecar metadata.
  DECIDED 2026-11-11:** one integrated system: a versioned
  export bundle (users/logins, profiles, library definitions
  + access, catalog metadata, watch history, segments) that
  imports back idempotently with a dry-run report; AND
  per-item metadata sidecars stored **with the media files**,
  so the metadata travels when files move. Item metadata
  lives in sidecars; per-user state (watch history, logins)
  lives in the bundle only. Media stays read-only unless a
  library opts into sidecar writing.
- [x] **D15 — Segments + autoplay. DECIDED 2026-11-11:**
  intros/credits are detected automatically (chapters first,
  then audio-fingerprint matching across a season's episodes,
  Jellyfin-intro-skipper style), stored per episode, and the
  player offers Skip (button or auto, per profile). Next
  episode autoplays behind a countdown card, per-profile
  toggle, riding the existing playback reporting.
- [x] **D16 — Notices: disk check scope + restart notice.
  DECIDED 2026-11-12:** the disk-space check covers only the
  folders Parlour writes to (cache, artwork) — a nearly full
  media drive is normal and raises nothing — warning below
  5 GB free, error below 1 GB. The "restart to apply" notice
  is supported by the model and the Dashboard banner but has
  no trigger until a setting can change at runtime (config is
  environment-only today).

---

## The parts, and when each gets worked on

| Part (crate / folder) | Job | Phase |
|---|---|---|
| `crates/server` | Binary: config, startup, HTTP API, embeds web UI | 1 |
| `crates/core` | Shared types: ids, client profiles, playback plans | 1 (grows) |
| `crates/db` | sqlx queries + migration runner | 1 |
| `crates/catalog` | Scanner, ffprobe ingest, matching, Emby import | 1 |
| `crates/metadata` | TMDB first, TVDB second | 1 |
| `crates/playback` | Playback decisions, audio and subtitle picks (pure) | 1–2 |
| `crates/jobs` | Postgres job queue + workers | 1 |
| `crates/transcode` | FFmpeg plans, NVENC/QSV/VAAPI/software backends | 2 |
| `crates/discord` | Optional in-binary Discord bot | 4 |
| `crates/mcp` | `parlour-mcp`, test tools over HTTP (D107) | — |
| `web/` | SvelteKit UI, embedded in the server | 1 |
| `clients/spike` | Kotlin code and tests the apps share (D56) | 3, 6 |
| `clients/android` | Phone and Fire TV apps, Compose and Media3 | 3 |
| `clients/ios` | iOS app: shared Compose screens, AVPlayer in Swift | 6 |
| — (parked) | Vega/Kepler TV app (React Native, `.vpkg`) — only if a Vega device is owned | — |
| `migrations/` | Schema, timestamped + append-only | 1 (grows) |

---

## Phase 1 — Direct-play MVP

Goal: **replace Emby at home for movies + TV** — log in, browse,
press play, resume where you left off, subtitles on.

### Milestone 1.1 — Foundations (`server`, `db`, `core`)
- [x] F1 (M) Config loading: env + `.env`, typed `Config` struct,
  fail-fast with a clear message on bad config
- [x] F2 (S) Bump workspace deps to current (axum 0.8.9, sqlx 0.9 —
  see D6); remember axum 0.8 path syntax is `/{id}`, not `/:id`
- [x] F3 (M) Tracing/logging setup (`tracing` + env filter),
  request-id per request, no secrets in logs — ever
- [x] F4 (M) DB pool in `db` crate + `sqlx::migrate!()` at startup;
  `/healthz` endpoint that actually checks the DB (a green check
  that lies is worse than none)
- [x] F5 (M) First real migration: `users`, `profiles`, `sessions`,
  `libraries`, `library_access` tables
- [x] F6 (S) Error type → HTTP mapping (JSON errors, no stack
  traces to clients); unknown routes return JSON 404, not HTML
- [x] F7 (M) Embed the built web UI in the binary (rust-embed) with
  SPA fallback; dev mode serves from disk instead
- [x] F8 (S) `docker compose up` runs the whole thing locally,
  healthcheck green, empty home page loads
- **Done when:** a fresh clone + `.env` boots, migrates, and serves
  the placeholder UI with a real DB behind `/healthz`.

### Milestone 1.2 — Users, profiles, invites (`server`, `db`)
- [x] A1 (M) Password hashing with `argon2`; login endpoint with
  rate limiting (per-IP + per-account backoff)
- [x] A2 (M) DB-backed sessions per D7: HttpOnly + SameSite cookie,
  token hash at rest, logout/revoke, session list per user
- [x] A3 (S) First-admin bootstrap: `PARLOUR_ADMIN_USER/PASSWORD`
  env used once if no users exist, then ignored
- [x] A4 (M) Invite-only sign-up: admin creates an invite link,
  invitee sets name + password; no open registration route exists
- [x] A5 (M) Profiles under a user: CRUD, optional PIN, avatar
  colour/initial; per-profile defaults (audio lang, subtitle
  lang/mode, remote bitrate cap)
- [x] A6 (M) Library access + rating limits enforced in SQL on
  every item query (someone else's library = 404, never 403)
- [x] A7 (S) Admin-only route guard; admin surfaces never render
  for normal users
- [x] A8 (S) In-app change password: `POST /api/v1/auth/change-password`
  + settings form; changing revokes the user's other sessions
- **Done when:** Jordan + Kayla + one invited friend can each log
  in with separate profiles, and the friend cannot see a private
  library even by guessing URLs.

### Milestone 1.3 — Catalog + scanner (`catalog`, `jobs`, `db`)
- [x] C1 (M) Second migration: `media_items`, `media_files`,
  `media_streams`, `subtitle_tracks`, `people`, `item_people`,
  `images` (paths/hashes only — image bytes stay on disk)
- [x] C2 (M) Library CRUD API (admin): name, kind, root paths
- [x] C3 (L) Folder walker: *arr/TRaSH naming conventions, video
  extensions allowlist, skip samples/extras by rule; fingerprint
  (path, size, mtime) skip for unchanged files
- [x] C4 (M) ffprobe runner: parse container, duration, codecs,
  resolution/HDR flags, audio + subtitle streams into
  `media_streams` / `subtitle_tracks`
- [x] C5 (M) TV structure: series → seasons → episodes from
  `SxxExx` naming; movies standalone; multi-file items supported
- [x] C6 (M) Scan as a **job** (`jobs` crate): manual trigger,
  per-library, progress + errors visible in admin; idempotent
  re-runs (stable content ids)
- [x] C7 (M) Filesystem watcher (`notify`) → debounce → targeted
  rescan job; plus a nightly full-scan job as the safety net
- [x] C8 (S) Missing-file handling: vanished files mark the item
  unavailable, never delete watch state
- **Done when:** pointing Parlour at the real movies + TV folders
  produces a correct, browsable catalog, and re-scanning changes
  nothing (idempotent).

### Milestone 1.4 — Metadata (`metadata`, `catalog`)
- [x] MD1 (M) TMDB client (API key from env/DB settings): search,
  movie + TV details, artwork URLs, provider ids stored on items
- [x] MD2 (M) Matcher: TMDB/TVDB id in folder/file name wins;
  else normalised title + year; low-confidence matches queue for
  manual fix, never silently guess
- [x] MD3 (S) Artwork download job: poster/backdrop/logo cached
  locally at two sizes; items without art get a generated tile
- [x] MD4 (S) Manual fix-match UI/API: search TMDB, pick the right
  one, re-fetch that item only
- [x] MD5 (S) TheTVDB client for episode ordering/metadata where
  TMDB is thin (second provider behind the same trait)
- **Done when:** ≥95% of the real library matches correctly with
  no hand-holding, and every miss is fixable from the UI.

### Milestone 1.5 — Web UI (`web/`)
- [x] W1 (M) API client + auth screens: login, profile picker
  (+PIN), invite acceptance page
- [x] W2 (M) Home: Continue Watching row, Recently Added,
  libraries row (data from 1.6 endpoints; shell can land first)
- [x] W3 (M) Library browse: poster grid, sort/filter (year,
  genre, unwatched), alphabet jump for big libraries
- [x] W4 (M) Item pages: movie detail; series → season → episode
  lists; cast row; "more like this" can wait
- [x] W5 (L) Player page: native `<video>` + HLS fallback, subtitle
  track picker (shows forced/default/SDH), audio track picker,
  resume prompt, keyboard shortcuts, progress reporting (1.6)
- [x] W6 (M) Search: Postgres FTS over titles/people to start;
  search-as-you-type with debounce
- [x] W7 (M) Settings: my profile/preferences; admin section —
  users + invites, libraries + scan buttons + job status
- [x] W8 (S) Empty/error states everywhere (no library yet, scan
  running, server unreachable) — a blank page is a bug
- **Done when:** Kayla can use it on the TV-browser/laptop without
  asking how anything works.

### Milestone 1.6 — Playback: direct play + remux (`playback`, `subtitles`)
- [x] P1 (M) Playback-info endpoint: given item + client profile +
  network kind, return the plan from `core`'s decision types
  (Phase 1 only ever answers DirectPlay or Remux, with reasons)
- [x] P2 (M) File streaming with HTTP Range (206, seeking works),
  correct content types, stream tokens (short-lived, signed) so
  media URLs aren't open to the world
- [x] P3 (M) Remux path: `ffmpeg -c copy` to HLS/fMP4 for
  containers the web player rejects (MKV → fMP4), segments cleaned
  up with the session
- [x] P4 (M) Playback reporting, same shape the big servers use:
  start / progress heartbeat (~10 s) / stopped → `watch_state`
  (position, played at ≥90%, play count, last played)
- [x] P5 (S) Mark played/unplayed + favourite endpoints + UI
- [x] P6 (M) Subtitles v1: sidecar + embedded **text** tracks
  extracted to WebVTT and served as tracks; forced-track
  auto-pick per profile language rules
- [x] P7 (S) Continue Watching + Next Up queries (resume items,
  next episode after a finished one)
- [x] P8 (S) Concurrent-session registry (who is watching what —
  admin view; needed later for transcode caps)
- **Done when:** a full movie and a full episode play start to
  finish in the browser with subtitles, survive a seek, and resume
  at the right second on a second device.

### Milestone 1.7 — Emby cutover (`catalog`)
Research baked in (2026-11-10): Emby serves its own OpenAPI at
`/emby/openapi.json`; auth is an API key via `X-Emby-Token`; user
state lives on items' `UserData` (`Played`,
`PlaybackPositionTicks`, `PlayCount`, `LastPlayedDate`,
`IsFavorite`); **match by `ProviderIds` (TMDB/TVDB), never by
title**; note Emby keys watch state by provider id, so duplicates
of one film share state — import by title, not by file.
- [x] E1 (M) Read-only Emby client in `catalog`: list users,
  page items with `ProviderIds` + `UserData`
- [x] E2 (M) Importer job: map Emby user → Parlour profile (manual
  mapping screen), apply played/position/favourites by provider
  id; dry-run mode prints the counts first
- [x] E3 (S) Import report: matched / unmatched / ambiguous counts;
  unmatched items listed so nothing is silently lost
- [ ] E4 (S) Cutover checklist run: Parlour on 8585 beside Emby for
  a week of real use → fix the top pains → D1 port swap
- **Done when:** Continue Watching looks the same in Parlour as it
  did in Emby, for both Jordan and Kayla.

### Phase 1 definition of done (the whole thing)
A week of real household use with Emby off: movies + TV, two
users + profiles, subtitles on, resume working, zero "we had to
go back to Emby for X" moments.

---

## Phase 2 — Transcoding (`transcode`, `playback`, `subtitles`)

### Build order (D49, decided 2026-12-12)

`docs/STREAMING.md` has the review and the reasons: §4 for issues
S-1–S-8, §5 for the robustness items, §6 for the stages. Work top
down. Each stage ships on its own. **There is no quality picker
anywhere (D46):** the player chooses each rung, and the server
shares its uplink.

| Stage | Tasks, in order | GPU? |
|---|---|---|
| 0 | T18, T19 | No |
| A | T20, T21, T22, T23, T24 | No |
| B | T25; T1 (software); T10; T29; T30; T2; T3 (software, 1–2 rungs built, Sullivan check pending); T13; T12 | No |
| C | T26 (NVENC, then VAAPI, then QSV: D48); T1 (hardware); T11; T6; T27 | Yes |
| D | T3 (the full ladder); T15; T16; T7; T8 | Yes |
| E (not yet placed) | T4; T5; T14; T17; T28 | Yes |

T9 (public-listener hardening) isn't a streaming stage. It lands
before any public listener, with T19 (done) and N10's PIN limit.

T30 was proposed by the 2026-12-13 review (R1), and built after
T29 (2026-12-14, D71).

**How each open item below is written (2026-12-13).** The Stage B
items carry their steps, their tests, the docs they update, when
they're done and what they need first. The later stages carry
enough to start from, and their PRs add the rest. A value marked
*proposal* is the builder's call: the PR records it in DECISIONS
(the next D number), and the owner can overrule it.

- [x] T18 (S) **Stage 0: clean shutdown and interrupted jobs.**
  Review H3 (2026-12-03 H1); STREAMING.md §5 item 7.
  - At boot, before the workers spawn, mark every `running` job
    `failed` with "interrupted by a server restart".
  - Add SIGTERM to the shutdown future beside Ctrl-C
    (`tokio::signal::unix::signal(SignalKind::terminate())`).
  - Set `init: true` in `docker-compose.yml`, or put tini in the
    image, so FFmpeg children are reaped.

  Test: a DB flow seeds a `running` row and sees it failed after
  the recovery runs. Depends on: nothing.

  *Done 2026-12-12:*
  - **Boot reset.** `parlour_jobs::fail_interrupted` fails every
    `running` job. It adds "interrupted by a server restart"
    (`parlour_jobs::INTERRUPTED`) after the job's earlier errors and
    keeps its progress and start time. `main.rs` runs it after the
    migrations and the admin bootstrap, before any worker, and logs a
    warning with the count. If that update fails, the server logs it
    and starts anyway, as it did before.
  - **Stopping.** The server stops on SIGTERM or Ctrl-C. It stops
    taking connections and gives open requests 5 s
    (`SHUTDOWN_GRACE` in `main.rs`), then exits with status 0. A
    player mid-stream never finishes on its own, so without the bound
    every stop during playback would still end in Docker's SIGKILL.
  - **Init.** `docker-compose.yml` sets `init: true`, chosen over
    tini in the image because the cutover deploys with this compose
    file (CUTOVER.md). Docker's init is tini anyway.
  - **Test.** `interrupted_jobs_flow` seeds two `running` jobs (a
    scan with a file error, and an export) and one job each that is
    queued, succeeded and failed. One run fails exactly the two, and
    the library's automatic scans are no longer held back. The other
    three rows are unchanged, a second run finds nothing, and the
    queued job can still be claimed.
  - **Not fixed by this: review M6.** A stop still cancels a running
    scan at its next `await`, which can fall between a file's row and
    its streams, just as a kill could. M6 has its own task under
    Cross-cutting.
- [x] T19 (M) **Stage 0: trusted proxies, and the server decides
  the network.** D59; review M9, M5; S-4.
  - An admin-set list of trusted proxy addresses or CIDRs. The
    build proposes where it's set (environment or an admin page).
    An empty list keeps today's behaviour.
  - From a listed peer, the client's address is the rightmost
    `X-Forwarded-For` entry that isn't a listed proxy. Anyone
    else's forwarded headers are ignored.
  - That address feeds the login limiter (`auth.rs` `ClientIp`),
    `sessions.ip`, the Activity IP and the network kind.
  - The server classifies LAN, tailnet or remote from the address
    (private and Tailscale ranges; the build proposes whether
    they're configurable). It stops trusting `?network=`: the web
    hard-codes `network=lan` (`watch/[id]/+page.svelte:332`,
    `:557`).

  Tests: a spoofed header from an unlisted peer is ignored; the
  rightmost-untrusted rule; a table of addresses and their network
  kinds.

  *Done 2026-12-12:*
  - **The list.** It lives in the environment, as
    `PARLOUR_TRUSTED_PROXIES`: addresses or CIDR ranges separated by
    commas or spaces. A bad entry stops startup and names itself, and
    `/0` is refused. Unset or empty keeps the old behaviour. The
    reasons for the environment over an admin page are in D59's
    build note. The server logs at startup how many ranges it
    trusts.
  - **The address** (`crates/server/src/client_addr.rs`). From a
    listed peer, it is the rightmost `X-Forwarded-For` address that
    isn't a listed proxy. It reads across repeated header lines, and
    takes `ip:port` and `[v6]:port` hops. An unparseable hop stops
    the walk at the last good address. `ClientIp` (`auth.rs`) uses
    it, so it feeds the limiters for web and device sign-in,
    `sessions.ip`, the sign-in's Activity entry and Now Playing's IP.
  - **The network.** `client_addr::network_kind`: Tailscale's ranges
    are the tailnet; private, loopback, link-local and IPv6
    unique-local are the LAN; the rest is public. The ranges are
    built in. Video, live TV, audiobook and podcast playback-info
    all decide from the address and ignore `network=`. The web no
    longer sends it.
  - **Now Playing** shows the proxy's unverified first hop only
    while the list is empty. Once it's set, the card's IP is already
    the client.
  - **What changes for users.** The network a session records is
    now the real one. That would have made video's remote-bitrate-cap
    check run, so the same PR removed the check, its Settings box and
    its warning, at the owner's word (D46's note; T6 keeps the
    column). A device at home on Tailscale counts as tailnet, because
    the address can't tell home from away (ARCHITECTURE §3).
  - **Tests.** There are unit tests for the list, the walk (15
    cases, spoofing included), header lines that aren't text, and
    a table of addresses and their networks. Three mutations each
    failed them: no trusted-peer check, the leftmost address, and
    Tailscale counted as LAN. `trusted_proxy_flow` runs two servers
    on one database, one listing its proxy and one not. It checks
    sign-in, `sessions.ip`, Activity, the per-address lockout,
    playback-info's network and Now Playing's addresses, and that
    the server without a list ignores a forged header.
- [x] T20 (M) **Stage A: the remux path.** Review H1, M4; S-1.
  Separate PRs are fine.
  - The player catches and shows errors: `<video>` `onerror`, an
    hls.js error handler, and failures of `attach()`.
  - The playlist is served once the first segments exist, as an
    event playlist that ends as `vod`. Start time then stops
    scaling with file size.
  - The status is read before ensuring. A failed remux stays failed
    until its source changes, as AB10 does for audio.
  - Concurrent remuxes are capped.
  - HEVC gets `-tag:v hvc1`, then a Safari test.

  *Done 2026-12-12, in one PR (Safari test still to do):*
  - **The playlist from the first segments.** FFmpeg writes the
    remux as an event playlist. With `temp_file`, each segment and
    each version of the playlist appears only once complete.
    `…/hls/playlist.m3u8` answers once the playlist lists a segment,
    and grows until FFmpeg adds `#EXT-X-ENDLIST`. The server adds
    `#EXT-X-START:TIME-OFFSET=0`, so a player starts at the beginning
    rather than near the end, as it would with a live stream. It sends
    `Cache-Control: no-cache`. Before the first segment, the answer is
    503 with `Retry-After: 2` and a JSON code: `remux_queued` or
    `remux_running`. "Ends as `vod`" is taken to mean "ends": the
    finished playlist keeps FFmpeg's `EVENT` type plus
    `#EXT-X-ENDLIST` (D61).
  - **The status first; failures stick.** A remux is stamped with
    its recipe and the file's size and mtime
    (`playback::remux_stamp`). A failed remux answers
    `conversion_failed` (500, "this video could not be prepared for
    the browser"). It isn't run again until its file changes or the
    server restarts, AB10's rule. Only the playlist request and
    playback-info start a remux; segment requests only read. A file
    changed in place is remuxed again, and its old copy is never
    served for it: nothing is served until the job has emptied the
    folder (the `Starting` state). Every remux made before T20 has the
    old, empty stamp, so each is made again once, at its next play.
  - **The cap.** At most three remuxes run at once (`MAX_REMUXES`,
    D61). The next one waits for a slot, and the player says so.
  - **`hvc1`.** HEVC is copied with `-tag:v hvc1`. The Safari test
    is still to do: there's no Apple device here.
  - **The player.** It waits until the playlist reaches the start
    point plus 12 s, resume points included. Meanwhile it shows
    "Preparing the stream: 1:20 of 45:00 ready…" or "Waiting for
    another video to finish preparing…". It shows a message and a
    "Try again" button for:
    - a failed remux;
    - a playlist that hasn't grown for a minute (a wait for a slot
      excepted);
    - a fatal hls.js error;
    - a `<video>` error;
    - a failed `attach()`.

    While the playlist grows, the length the player reports is the
    file's. playback-info now carries `duration_ms`, so a part-made
    playlist can't mark the title played at 90%. hls.js gets
    `startPosition: 0`; T24 gives it the rest of its config, and
    recovery.
  - **hls.js first.** The player now uses hls.js wherever the
    browser has Media Source Extensions, as the live TV and radio
    players already did. The browser's own HLS is used only without
    them (iPhones before iOS 17.1). It used to try native HLS first,
    and Chromium now claims native HLS (`canPlayType` answers
    "maybe" in Chromium 158). But Chromium's player stops with
    `DEMUXER_ERROR_COULD_NOT_PARSE` on a playlist FFmpeg is still
    writing, while hls.js plays it; reproduced with a plain file
    server too. Desktop Safari and iOS 17.1+ therefore play remuxes
    through hls.js now (D61).
  - **What a viewer sees that's new.** A large file starts within
    seconds of the first segments, not after the whole copy. While
    the copy goes on, the scrubber covers only the part copied so
    far, and grows; seeking further waits for Stage B's seek
    restarts.
  - **Not fixed by this:**
    - the cache still grows, and nothing deletes a copy (T21, since
      done);
    - the audio track is still the first one (review M1; since
      fixed by T2, D72);
    - a remux nobody watches any more still runs to its end, and
      now holds a slot while it does. Nothing stops abandoned work
      yet. T12 (Stage B) reaps idle transcode sessions and could
      take remuxes too;
    - after a failure, "Try again" gets the same answer until the
      file changes or the server restarts.
  - **Tests.**
    - Unit tests: the arguments (an event playlist; `hvc1` for HEVC
      only), the stamp, and the served playlist's start tag.
    - Web tests (`web/tests/remux.test.mjs`) for the player's
      helpers in `web/src/lib/remux.ts`.
    - `remux_flow` runs the real server with a stand-in FFmpeg:
      - a real-time remux is served while it grows, then ends;
      - a file changed in place answers 503 rather than its old
        copy, then grows again;
      - a segment request starts nothing;
      - a broken file runs once per change of the file, asks for
        `hvc1` and tells the player;
      - a fourth remux waits for a slot, then runs.
    - Five mutations each failed the flow: failures retried, no
      serving while it grows, no cap, no `hvc1`, and serving before
      the folder is emptied.
    - A browser smoke test (Playwright's Chromium 158; not
      committed) ran the real server and web UI. Its stand-in FFmpeg
      remuxed at real time, so the playlist grew during playback.
      - A 60 s H.264/AAC MKV showed "Preparing the stream…". It
        played from 0:00 after about 13 s and kept playing while the
        playlist grew. Its reports carried the file's 60 s length.
      - A resume at 0:20 counted "0:06 of 0:32 ready…" up to the
        target, then played from 0:20.
      - A broken file showed its message and "Try again".
    - `transcode_fallback_flow` (AB10) had a race of its own. It
      looked for the AAC job's folder once, right after the first
      503, but the job makes it a moment later. It failed 3 runs in
      6 on the code before T20. It now waits up to 5 s for the
      folder.

  *Review 2026-12-13 (`docs/REVIEW-2026-12-13.md`):*
  - **R2, fixed.** The remux's FFmpeg and the subtitle extraction's
    now close stdin and are killed when the task waiting on them is
    dropped (`kill_on_drop`), as T1's runner is. Test:
    `a_dropped_extraction_stops_its_program`.
  - **R3, fixed (D69).** While a remux starts, a look at its
    playlist that never reaches the server (no answer, 502, 504) is
    tried again, instead of ending playback with the browser's own
    error text (`pollOutcome`, `stuckMessage` in
    `web/src/lib/remux.ts`).
  - **R1, fixed by T30 (D71).** A stalled FFmpeg held its slot
    until a restart; now it is stopped after 2 minutes without
    progress.
- [x] T21 (M) **Stage A: the cache budget.** D58; review H2;
  STREAMING.md §5 item 5.
  - One cache manager for what playback writes: remux output now,
    AB10's audio copies, extracted subtitles kept on disk, and
    T13's segments once built.
  - An admin setting for the size, 50 GB by default.
  - Least recently used goes first, and partially-watched titles
    are kept (D9's pinning). Eviction also starts below 10% free
    space on the cache's disk.
  - A remux job is stamped with the source's size and mtime. A
    file's cached output is deleted when its row goes away or
    changes, so a file replaced in place stops serving the old copy.
    *The stamp is done (T20):* a changed file is remuxed again, and
    its old copy is cleared then. What remains is deleting the copy
    of a file whose row goes away, or that is never played again.

  The build proposes what happens when the floor can't be met
  without evicting pinned titles.

  *Done 2026-12-12, in one PR (the judgment calls are D62):*
  - **One cache manager** (`crates/server/src/cache.rs`) for the
    remuxes (`remux/<file id>`), the AAC copies of book tracks and
    podcast episodes (`audio-aac/<id>`) and extracted subtitles
    (`subtitles/<track id>.vtt`). Live runs, export and import
    bundles, and any other name in the folder are left alone.
  - **The index is D9's** (`cache_entries`, migration
    `20261215000000_t21_cache.sql`). It holds one row per copy, with
    its size and last use. Serving a playlist, a segment, an AAC copy
    or a subtitle writes the use, at most once a minute per copy. Each
    sweep measures the folders first and brings the rows in line.
  - **A sweep, in order:**
    - copies whose file, track or episode is gone (or whose episode's
      download is) go;
    - then, least recently used first, unpinned copies go while the
      cache is over its size or the disk has under 10% free;
    - then pinned copies go, only while the disk is still under 10%
      free (the proposal, D62). Activity records it, and a
      `cache_floor` notice stays up while the floor can't be met.
    - Pinned is partway through for any profile, by the rules of the
      Continue watching and Continue listening rows.
    - A copy being made, or served in the last 15 minutes, never goes.
  - **Room before a remux.** A sweep makes room for the file's size
    before FFmpeg starts. If the copy can't fit on the disk even
    then, with 1 GB to spare, the playlist answers 507 `cache_full`
    and the player shows the message. Starting the video again tries
    again; polls don't.
  - **When sweeps run:** 30 s after start, every 10 minutes, 5 s
    after a cache job finishes, and when an admin saves the size or
    clicks "Clean up now".
  - **The setting:** Server → Streaming (`/admin/streaming`), whole
    GB, 50 by default, in `cache_settings`. It applies at once. The
    page shows what the cache holds by kind, the disk's free space
    and floor, and the last sweep. `GET`/`PUT /api/v1/admin/cache`
    and `POST /api/v1/admin/cache/sweep`. A save is audited as
    `playback.cache_settings`. Neither new table travels in a bundle
    (IMPORT-EXPORT.md §8).
  - **What changes for users.**
    - The cache no longer fills the disk.
    - A remux nobody has played for a while may be gone, and is made
      again at its next play.
    - The copy of a title someone is partway through is kept unless
      the disk runs low.
  - **Not fixed by this:**
    - a remux nobody watches any more still runs to its end (T12);
    - pinning has no expiry (D62 says when to ask for one).
  - **Tests.**
    - Unit tests: the planner (orphans, oldest first, ties, pinned,
      in use, the floor, the reserve, an unmeasured disk); key
      parsing; the scan, on a real folder; the once-a-minute use
      record and its bound; the disk measurement.
    - `cache_flow` runs the real server, with copies made by hand
      as sparse files and the disk the floor sees set by the test. It
      checks:
      - the setting's validation, audit and immediate sweep;
      - the order of eviction, leaving alone what isn't a copy, and
        the index following the disk;
      - serving marking a copy used, and in-use and pinned copies
        kept over the size;
      - the floor taking a pinned copy, with the notice and its
        clearing;
      - no room (a 507, not retried by polls, retried by starting
        again);
      - room made before a remux.
    - Eight mutations each failed the flow: pinned copies treated
      as unpinned, serving not marking use, orphans kept, polls
      retrying a 507, no room never reported, the floor sparing
      pinned copies, starting again not retrying, and copies in use
      left unprotected.
- [x] T22 (M) **Stage A: audio-only transcode for video.** S-2.
  - When the video is playable but the audio isn't, serve
    `-c:v copy -c:a aac`. That covers DTS, TrueHD, and AC-3 or
    E-AC-3 where the device's report says so (T23).
  - Stereo first. A 5.1 AAC rendition is §5 item 9's later option.
  - When the video itself can't be decoded, refuse with a plain
    message until Stage B exists. Don't serve a remux that can't
    help.

  `decide()` gains the plan, with table tests for every row. This
  is the first transcode a video gets.

  *Done 2026-12-12, with T21 in one PR (the judgment calls are
  D63):*
  - **The plan.** `decide()` (`crates/playback/src/lib.rs`) checks
    the first video and first audio stream, and the container,
    against the client's set:
    - all three play: direct play;
    - only the container doesn't: Remux, `ContainerUnsupported`
      (T20's copy);
    - the sound doesn't: Transcode, `AudioCodecUnsupported`;
    - the video doesn't: Transcode, `VideoCodecUnsupported`.
    - A codec the probe didn't name counts as playable.
      `CodecUnsupported` stays, for audio-only media (AB10).
  - **The sound converted.** `AudioCodecUnsupported` is served as a
    second remux: the video copied, the sound as AAC-LC stereo,
    48 kHz, 192 kb/s (`-c:v copy -c:a aac -ac 2 -ar 48000 -b:a
    192k`).
    - It has its own folder (`remux-aac/<file id>`), address
      (`/api/v1/stream/{file}/hls-aac/…`) and recipe
      (`remux-aac-1`), so one file can have both copies.
    - The rest is T20's and T21's: the growing event playlist, the
      three slots, the stamp, sticky failures, room made first, and
      the cache manager's `remux` kind.
    - The session's plan says the video is copied and the sound
      transcoded.
  - **The video refused.** `VideoCodecUnsupported` answers 422
    `unplayable` with a plain message, and nothing is started.
    Stage B replaces the refusal with a transcode.
  - **What changes for users.**
    - A film with DTS or TrueHD sound plays in the browser with its
      sound converted. Before, the copied sound couldn't be decoded:
      in headless Chromium the copy didn't play at all.
    - A film whose video the browser can't decode (MPEG-2, VC-1,
      MPEG-4 Part 2) says so at once, instead of a remux that never
      plays.
    - The player says "Sound converted for your browser, which
      can't decode this file's sound". Now Playing says "HLS (remux,
      sound converted)", and that the sound is converted to AAC
      stereo.
    - Video playback-info no longer carries a codec warning: the
      sound is converted and the video refused (D63).
  - **Not changed:** `WEB_CAPS` still lists AC-3, E-AC-3 and HEVC.
    T23 replaces the table with each browser's report.
  - **Tests.**
    - Unit tests: the Stage A table (21 rows, the browser and an
      app); the refusal's wording; both remuxes' arguments, folders,
      addresses and stamps; both folders' cache keys and the scan;
      the web's plan line and error sentences.
    - `audio_transcode_flow` runs the real server and FFmpeg on DTS
      5.1, TrueHD 5.1, MPEG-2 and plain H.264/AAC films in MKV. It
      checks:
      - the plan, the address and FFmpeg's arguments;
      - ffprobe on the served segments: H.264 copied, AAC, two
        channels, 48 kHz;
      - the session's per-stream modes;
      - direct play for an app that decodes DTS or MPEG-2;
      - the refusal, with no job started;
      - the plain copy, its sound untouched;
      - one file's two copies kept apart and both indexed;
      - access to the new address.
    - Eleven mutations each failed the flow: the sound copied, not
      converted; no downmix; the converted remux for a video the
      browser can't decode; a job started before the refusal; both
      remuxes in one folder; the converted remux announced at the
      plain address; the session saying the sound was copied; the new
      address skipping the access check; the plan ignoring the sound;
      every client given the browser's table; and the cache manager
      not knowing the new folder.
- [x] T23 (M) **Stage A: devices report what they can play.** D60;
  review M3; S-3, §5 item 13.
  - The web probes `MediaSource.isTypeSupported` and
    `MediaCapabilities.decodingInfo`: containers, video codecs and
    profiles (HEVC as `hvc1`), audio codecs and HDR. It sends the
    result with playback-info.
  - The decision engine plans from the report. `WEB_CAPS` and
    `NATIVE_CAPS` (`crates/playback/src/lib.rs:62`, `:73`) stay as
    the fallback for a client that reports nothing.
  - `decide()` starts reading `hdr_format`.
  - The PR documents the report's shape for the apps, which report
    from the OS.
  - *Note from T22:* a remux carries the sound in fMP4, whatever the
    source's container, so the report should test sound codecs in MP4
    (`audio/mp4; codecs=…`). FFmpeg 6.1 copies Vorbis, Opus and FLAC
    from MKV into fMP4 without complaint, so the remux won't catch a
    browser that can't decode them there.

  Pure-function tests use fixture reports for the main browsers.

  *Done 2026-12-12 (the judgment calls are D64):*
  - **The report.** `POST /api/v1/items/{id}/playback-info` takes
    `{"caps": …}`: the containers the device plays as files, each
    with its codecs; the codecs it decodes in HLS; the video codecs
    it decodes at 10 bits; and the HDR formats it shows. The `GET`
    stays, for a client that sends nothing. ARCHITECTURE §4 ("What a
    device reports") has the contract for the apps.
    - A report with a bad name, or too many, is a 400 that says
      why. JSON of the wrong shape is a 422, and over 16 KiB a 413.
      One that names no video codec is set aside for the table.
    - Nothing is kept. The answer and the session's plan say what
      the plan came from (`decided_from`: `report` or `table`).
  - **The plan.** `decide()` (`crates/playback/src/lib.rs`) plans
    from the report, in T22's order: direct play when a listed
    container opens the file with both its codecs; else the video
    refused, the sound converted, or the remux, by the HLS lists.
    - HDR10 and Dolby Vision video needs its codec in `ten_bit`.
      HLG doesn't.
    - The HDR screen changes no plan until T4. The session records
      `hdr_shown`, and Now Playing says "shown as SDR".
    - WebM is told from Matroska by the extension
      (`container_for_plan`), so a `.webm` file can play as it is.
    - `WEB_CAPS` and `NATIVE_CAPS` stay, as `DeviceCaps::table`,
      the fallback. All of T22's rows plan as before.
  - **The web.** `web/src/lib/caps.ts` tests the browser once per
    page load, within 2 s: Media Source Extensions for HLS (sound in
    MP4, as the note above says), MediaCapabilities for files, and
    HDR only on an HDR screen. The player sends the report with
    playback-info, and the next episode's too. Now Playing says
    what the plan came from.
  - **Measured** in headless Chromium 158 on Linux, with no GPU:
    H.264, VP9 and AV1, all at 10 bits too; no HEVC and no Dolby
    Vision. AAC, Opus and FLAC in HLS; MP3 too as an MP4 file. No
    AC-3, E-AC-3, DTS, TrueHD or ALAC. The test took 53 ms.
  - **What changes for users.**
    - In such a browser, AC-3 and E-AC-3 sound is converted to AAC,
      where the table sent it on unchanged, and HEVC video is
      refused with a plain message.
    - A browser whose test says it plays them gets them as they
      are. Only headless Chromium was measured.
    - A WebM file plays as it is rather than through a remux.
  - **Not done:** bit depth and the Dolby Vision profile aren't in
    the catalog (T29, done 2026-12-14). An app's report waits for the
    apps (Phase 3).
  - **Tests.**
    - Unit tests: the tables as the fallback (every T22 row
      unchanged); 13 files against four browsers' reports; the
      10-bit rule; `hdr_shown`; WebM by its extension; names matched
      without case; the report read, set aside and refused; the web
      probe against stand-in answers (MSE, `canPlayType` alone, HDR
      screens, containers with no video).
    - `device_report_flow` runs the real server and FFmpeg on six
      films (AC-3 in MP4, E-AC-3 and MP3 in MKV, two WebMs, and
      10-bit HDR10 HEVC). It checks the table against a measured
      Chromium report and an example Safari one:
      - the plan and its address;
      - FFmpeg's arguments, and ffprobe on the served segments;
      - direct play of WebM with no job started;
      - the 10-bit rule's refusal;
      - `hdr_shown` and `decided_from` in the session;
      - 400, 422 and 413 for bad reports, with no job started;
      - the set-aside reports, and that nothing is kept.
    - Fourteen mutations each failed a test: the report ignored;
      `decided_from` always `report`; WebM not told by its extension;
      MP4 not opening as `mp4`; no 10-bit rule; HLS sound judged by
      the file lists; the table claiming an HDR screen; `hdr_shown`
      never set; no name check; no body limit; an empty report not
      set aside; and, in the web probe, "maybe" counted, HDR tested
      on an SDR screen, and a container with no video kept.
  - **Found:** the apps' table lists `ts` and `m2ts`, which never
    match the catalog's `mpegts` (D64). Left as it is.
- [x] T24 (M) **Stage A: hls.js recovery and QoE.** §5 items
  10–12; part of T15, brought forward.
  - Pin hls.js (R9) and give the VOD player a config.
  - On a fatal error, recover in this order:
    1. `NETWORK_ERROR` → `startLoad()`;
    2. `MEDIA_ERROR` → `recoverMediaError()`;
    3. `swapAudioCodec()` plus `recoverMediaError()`;
    4. reload at the position;
    5. a plain message.
  - Start from the live player's config and fatal-error handler
    (`watch/live/[id]/+page.svelte:178-185`). On a fatal error it
    re-asks for the channel and reattaches, at most once a minute,
    and otherwise shows a message (`:222-247`). A VOD player
    resumes at its position instead.
  - Record QoE per session, kept on the server and posted with the
    stopped report: startup ms, rebuffer count and time, rung
    switches, dropped frames and average bitrate.
  - Seed the start rung from the device's last measured bandwidth
    (S-7).

  *Done 2026-12-12 (the judgment calls are D65):*
  - **The pin and the config.** hls.js is pinned to exactly 1.7.4
    (the web half of R9). The VOD player gets `capLevelToPlayerSize`
    and `capLevelOnFPSDrop`, besides T20's `startPosition: 0`.
    - T15's EWMA and segment-retry values are already 1.7.4's
      defaults.
    - Its buffer profile waits for a ladder to play: T10's table,
      once T3 encodes it.
  - **The ladder** (`web/src/lib/recovery.ts`) takes the task's
    steps in its order. D65 sets the rules:
    - each step is taken once per spell of trouble, and a spell ends
      after 10 s of playback;
    - a reload comes at most once a minute;
    - a refused request (a 4xx) and an error about the playlist go
      straight to a reload;
    - a direct-play file can only reload;
    - while hls.js plays, the page leaves the `<video>`'s own errors
      to it;
    - the player says what it is trying, and a viewer's pause and
      an admin's stop stand.

    hls.js 1.7.4 already loads a failed segment again, 6 times over
    31 s, on a one-rung stream. So a blip shorter than that never
    reaches the ladder.
  - **QoE** (`web/src/lib/qoe.ts`). Each playback measures:
    - startup, from the viewer's ask;
    - stalls, by count and time, not counting seeks;
    - the time played;
    - rung switches;
    - dropped and total frames, across media resets;
    - the average bitrate, from the segments;
    - hls.js's bandwidth estimate, once it has measured something;
    - the recoveries, and the error if playback gave up.

    The stopped report carries them. It now also goes out when the
    tab closes or reloads (`pagehide`).
  - **On the server.** `playback_qoe` (migration `20261216000000`)
    keeps one row per video session, from the stopped report.
    - The report is never refused for its `qoe`.
    - A second report updates the row.
    - `GET /api/v1/admin/playback/quality` pages the rows for the
      "Playback quality" table in Server → Sessions.
    - The Activity clean-up removes rows after 90 days
      (`quality_deleted`). The table isn't in the bundle.
  - **The start estimate (S-7).** playback-info's
    `last_bandwidth_kbps` is the newest measurement by the same
    device (a sign-in or a device token) on the same kind of
    network. The web starts hls.js's estimate there. Without one it
    uses `navigator.connection.downlink`, and without that, hls.js's
    own rule.
  - **Not done:** a start that fails before the start report records
    nothing. Live TV and audio aren't measured. The apps can't ask
    for video playback-info yet (Phase 3).
  - **Tests.**
    - Unit tests: the report reader on the server (6), the ladder
      (16), and the meter and its labels (15).
    - `qoe_flow` runs a 2 s film through the real server. It checks:
      - the row and its context, and the second report;
      - the estimate by device and by network: the newest measured
        session wins, and an unmeasured one doesn't count;
      - a bad `qoe` costs nothing, and a report with no session id
        keeps nothing;
      - another profile can't overwrite a row;
      - a device token's row;
      - the admin page's order, paging and access;
      - the 90-day clean-up.
    - A browser smoke ran headless Chromium against the real server,
      injecting segment faults:
      - one-off faults that hls.js absorbed;
      - 7 cut-off requests, then `startLoad`;
      - 7 refused requests after a resume, then a reload from the
        same place;
      - a segment that was never there: a reload, then the message,
        72 s after playback started;
      - a failed append: a media reset that played on by itself;
      - a pause during a reset, which stood;
      - a direct-play file's numbers, sent as its tab closed;
      - the admin table.
    - Mutations:
      - 12 in the ladder and the meter each failed a unit test, one
        only after a test was added: a second reload in one spell.
      - 4 of 5 in the page failed the smoke. The fifth removed the
        page's own resume after a media reset, which hls.js 1.7.4
        also does, so the smoke can't see it.
      - 4 of 5 on the server failed `qoe_flow`. The fifth removed the
        profile check on the insert's conflict guard. That check
        can't be reached: the insert runs only for the profile's own
        session.
  - **Found:**
    - On a one-rung stream hls.js retries a 4xx or a cut-off
      request too, despite its own comment (D65).
    - The frame counts start again on a reload, which a reading
      taken only at the end missed. They are now read at every
      timeupdate.
- [x] T25 (M) **Stage B: the new image.** D47; S-5.
  - The runtime moves to Debian 13 (FFmpeg 7.1).
  - Add the Intel and AMD VA-API drivers, Intel's oneVPL runtime
    and `vainfo`. Check the package names and Debian components:
    the Intel driver's full build is in non-free.
  - NVIDIA comes through the Container Toolkit
    (`NVIDIA_DRIVER_CAPABILITIES` with `video,compute,utility`).
  - Compose gets opt-in profiles for NVIDIA, Intel and AMD. A
    CPU-only install still works.

  The PR records `ffmpeg -encoders` and `-hwaccels` from inside the
  image. Don't try it on the live test instance or production.

  *Done 2026-12-13 (the judgment calls are D66):*
  - **The image.** Every stage is Debian 13. The runtime adds FFmpeg
    7.1, Intel's VA-API driver in its full build (from non-free) and
    the older i965 one, Intel's oneVPL runtime, Mesa's VA-API drivers
    and `vainfo`. It sets
    `NVIDIA_DRIVER_CAPABILITIES=video,compute,utility`. It is about
    644 MB unpacked, and a pull downloads about 231 MB.
  - **Compose.** `docker-compose.nvidia.yml`, `.intel.yml` and
    `.amd.yml` each give `parlour` one vendor's GPU. An install picks
    one with `COMPOSE_FILE` in `.env`, as `.env.example` shows. They
    are override files, not profiles: a profile can't add a device to
    a service. Without one, nothing changes.
  - **What FFmpeg 7.1 offers in the image:** NVENC, QSV, VAAPI and
    Vulkan encoders, but no AMF, and the hwaccels `vdpau cuda vaapi
    qsv drm opencl vulkan`. The PR has the full lists. QSV needs
    Tiger Lake or newer, since Debian 13 has no Media SDK.
  - **Checked** (there's no GPU here, so nothing ran on one):
    - the image built from the committed `Dockerfile`, on local
      stand-ins for the base images (each the real image plus this
      session's proxy certificate);
    - the image's own server, on a fresh database: it migrated,
      scanned two films with ffprobe 7.1, converted an AC-3 film's
      sound with FFmpeg 7.1, and played an MP4 as the file;
    - every flow, run inside the image with its FFmpeg 7.1, each on a
      fresh database: 64 of 66 passed, and the other two pass since
      their fixtures were fixed (below);
    - compose's config, with no GPU file and with each one.
  - **Found:**
    - FFmpeg 7.1's command line ignores `-color_trc` and
      `-color_primaries` given as output options, and takes colour
      from the frames. Nothing in Parlour sets them, but
      `device_report_flow`'s HDR10 file came out unmarked; its frames
      are now marked with `setparams`. T3 and T4 should mark colour
      on the frames too.
    - `listening_flow` expected an exact 30000 ms from a 30 s MP3,
      which FFmpeg 6.1 and 7.1 both read as 30041 ms. It now allows
      100 ms over.
- [ ] T26 (L) **Stage C: hardware backends, one PR each, in D48's
  order.**
  1. NVENC: `h264_nvenc`, NVDEC, `scale_cuda`. *Built 2026-12-15
     (D77); the run on the owner's GeForce is still owed: the card,
     the driver, the test encode's result and a real session's speed.*
  2. VAAPI for Intel and AMD: `h264_vaapi`, `scale_vaapi`. *Built
     2026-12-16 (D79); a run on an Intel or AMD host is still owed:
     the GPU, the driver, the test encode's result and a real
     session's speed.*
  3. QSV through oneVPL. *Built 2026-12-16 (D80); a run on an Intel
     host (Tiger Lake or newer) is still owed: the GPU, the driver,
     the test encode's result and a real session's speed.*

  Each implements `HwBackend` (`crates/transcode`) and passes T1's
  real test encode. Each handles mixed pipelines: hardware decode
  with software encode, and the reverse. Depends on: T1, T3, T25.
  - **Each PR:**
    - the backend's `kind`, `encoders`, `test_args` and T3's
      `build_args`. It keeps the software ladder's keyframe, segment
      and rate rules: 2 s GOP, forced keyframes, capped quality (§5
      item 8);
    - the decoder for each source codec and bit depth, from what
      FFmpeg reports. A source the card can't decode (NVDEC has no
      10-bit H.264, for example) is decoded in software and encoded
      on the card. The plan says which, and Now Playing shows it;
    - T1's hardware part for that vendor (see T1);
    - the compose override T25 made for that vendor, checked on a
      real card.
  - **Tests:**
    - golden argument lists for each plan and pipeline;
    - T1's parsers, run on captured `nvidia-smi` and `vainfo` output;
    - the choice of decoder, as a pure function.

    CI has no GPU, so each PR also records a run on the owner's
    hardware: the card, the driver, the test encode's result and a
    real session's speed. It says plainly what wasn't run.
  - **Docs:** ARCHITECTURE §5, STREAMING §3, and a DECISIONS entry
    for each vendor's choices.
  - **Needs the owner:** a host with the card. NVENC's is the
    GeForce (D48). Intel and AMD need whichever host has one.
- [x] T27 (M) **Stage C: fallback chain and speed watchdog.** §5
  items 1–2.
  *Failover half done 2026-12-15 (D78): a run failing before its first
  segment moves its unserved sessions to the next backend; Now Playing
  shows the encoder and the reason; three failed sessions in a row put
  a backend aside until the next test. D83 adds the speed watchdog,
  including one retry per missing segment and a warning at one rung.*
  - Each session falls back NVENC → VAAPI or QSV → software. It
    fails over on spawn errors, such as the NVENC session cap, and
    Now Playing shows the reason.
  - Read FFmpeg's `-progress`. When `speed` stays below about 1.1×,
    drop the top rung or rungs. When no segment appears within two
    segment durations, restart from the last complete segment.

  Depends on: T26, T11.
  - **Progress:** T30's reader, which T30 builds for stalled copies.
  - **Failover:** a spawn that fails, or a backend that errors
    before its first segment, moves the session to the next backend
    at the same segment.
    - The reason stays on the session, for Now Playing and T8.
    - *Proposal:* a backend that fails three sessions in a row counts
      as failed until T1 tests it again.
  - **Speed:** *proposal:* `speed` below 1.1× for 20 s restarts the
    ladder at the next segment boundary, one rung fewer. A session
    already at one rung stays, and Now Playing says it is behind.
  - **Tests:**
    - the rules as tables: progress samples in, action out;
    - a flow with a stand-in FFmpeg that fails to start, then one
      that runs slowly.
  - **Docs:** STREAMING §5 items 1–2; ARCHITECTURE §5.
- [x] T28 (M) **Stage E: trickplay thumbnails.** §5 item 14. A
  background job makes scrub thumbnails per file, and the web
  scrubber shows them. Not placed yet (D49).
  *Done 2026-12-17 (D90).* One 320 px keyframe every 10 s, 10 × 10 per
  JPEG sheet, made by a `trickplay` job in T14's window into the cache
  (kind `trickplay`). Playback-info names them; the web player's own
  scrub bar shows the one under the pointer. `trickplay_flow` checks
  the tiles' colours against a red/green/blue clip. Only the web
  player shows them yet.
  - **Build:** a job kind that writes each file's frames as tiled
    images, with an index of their times.
    - *Proposal:* one 320 px frame every 10 s.
    - The images go into the cache under a kind of their own, keyed
      by the source stamp.
    - It runs off-peak, within T11's budget when a card decodes.
  - **Web:** the scrubber shows the frame under the pointer.
  - **Tests:** the index's times; a flow on a generated clip.
  - **Docs:** DECISIONS for the interval, size and format.
- [x] T29 (S–M) **Stage B: the scan records bit depth and the
  Dolby Vision profile, and the frame rate and rotation.** Found by
  T23 (D64). The frame rate and rotation are D68's "left for T3", so
  one re-probe covers all four. Before T2, which plans from them.
  *Done 2026-12-14 (D70).*
  - **The probe** reads each video stream's bit depth (the raw depth,
    else the pixel format's), its Dolby Vision record's profile and
    base-layer compatibility id, its average frame rate (to 3 places)
    and its display matrix's rotation. A value it can't read is null,
    never a failed probe.
  - **The migration** `20261217000000_t29_video_facts.sql` adds the
    five `media_streams` columns, each with its range CHECK, and
    `media_files.probe_version` (0 for every row before it).
  - **The re-probe.** A scan probes an unchanged video file again
    when an older probe read it (`PROBE_VERSION`, 1 now), once. It
    replaces only the container, the duration and the streams: the
    subtitle tracks keep their ids, and segment detection and the
    fingerprint stand. A re-probe that fails leaves a file that read
    well as it was, to be tried at the next scan. The scan's report
    counts them as `reprobed_files`.
  - **R8.** Every ffprobe, and the cover extraction, runs through
    `tokio::process` with stdin closed, `kill_on_drop` and a 60 s
    limit (`PROBE_LIMIT`): the video and audiobook scans, the
    podcast download's check and the chapters route. One that runs
    out of time is a probe error. `PARLOUR_FFPROBE` and
    `PARLOUR_FFMPEG` name the tools for all of them.
  - **Planning.** Video of more than 8 bits needs its codec in the
    report's `ten_bit`; an unknown depth keeps D64's HDR rule. Dolby
    Vision whose base layer is 0 (profile 5) needs `dolby_vision` in
    `hdr`, and a client that sends no report is refused it. The
    refusal names the rule. The web tests Dolby Vision as profile 5
    (`dvh1.05.06`).
  - **Now Playing** names the base layer a client shows of Dolby
    Vision it doesn't show (`hdr_shown_as`): "DOLBY VISION (shown as
    HDR10)" for profile 8.1 on an HDR10 screen, where T23 said "shown
    as SDR".
  - **Checked:**
    - unit tests: the eight fixtures (real ffprobe 6.1 output, made
      by `make.sh` beside them, which gives the same bytes again);
      pixel formats, frame rates, rotations and out-of-range records;
      a probe that hangs is stopped; `decide()` for each fixture
      against five reports and both tables; the refusals' words;
    - the same clips read by Debian 13's ffprobe 7.1.6, the image's:
      the same value in every field the probe reads;
    - `video_facts_flow` with a stand-in ffprobe: the scan stores
      the facts; a second scan probes nothing; version 0 re-probes
      once and keeps the subtitle id, segments and fingerprint; a
      failed re-probe keeps the file and is retried; a hang is
      stopped at 3 s, its process killed, and isn't retried; the
      10-bit H.264 and profile 5 refusals and plays; what the session
      says profile 8.1 is shown as on HDR10, SDR and Dolby Vision
      screens;
    - mutations: without the re-probe, without the kill, without
      the depth rule or the Dolby Vision rule, or with the base layer
      ignored or left out of the session, the tests fail.
  - **Left for the owner:** the other half of "Done when", a re-scan
    on the test instance. It waits for the deploy after merge, which
    isn't an agent's to do (AGENTS.md). The scan then reports
    `reprobed_files` in its activity entry.
  - `media_streams` gains the video stream's bit depth (ffprobe's
    `bits_per_raw_sample`, else its pixel format: `yuv420p10le` is
    10) and its Dolby Vision profile (the `DOVI configuration
    record` side data's `dv_profile`).
  - `decide()` then asks for `ten_bit` for any 10-bit video, such as
    the SDR 10-bit H.264 of anime encodes, not only for HDR10 and
    Dolby Vision. A Dolby Vision profile 5 file, which has no HDR10
    base layer, needs a device that shows Dolby Vision. Today the
    probe's comment assumes every Dolby Vision stream has one.
  - The scan skips unchanged files, so files already in the catalog
    need a one-time re-probe.

  *Detailed 2026-12-13 (REVIEW-2026-12-13):*
  1. **The probe** (`catalog/src/probe.rs`).
     - `FfStream` gains `bits_per_raw_sample`, `pix_fmt` and
       `avg_frame_rate`.
     - From `side_data_list`, it reads the Dolby Vision record's
       `dv_profile` and `dv_bl_signal_compatibility_id`, and the
       display matrix's `rotation`.
     - **Bit depth:** `bits_per_raw_sample` when above 0. Otherwise
       the pixel format: `yuv420p10le` and `p010le` are 10,
       `yuv420p12le` is 12, the plain 8-bit formats are 8. Otherwise
       unknown.
     - **The HDR comment is corrected.** It says every Dolby Vision
       stream carries an HDR10 base layer, which isn't so:
       | Dolby Vision profile | Base layer |
       |---|---|
       | 5 | None |
       | 7 | HDR10 |
       | 8.1 | HDR10 |
       | 8.4 | HLG |
  2. **The migration** `20261217000000_t29_video_facts.sql`, then
     `touch crates/db/src/lib.rs`. It adds nullable columns to
     `media_streams`, each with a range CHECK:
     - `bit_depth`;
     - `dv_profile` and `dv_compat`;
     - `frame_rate` (frames per second, from the rational);
     - `rotation` (degrees).
  3. **Both inserts.** `catalog/src/scan.rs:606` writes the new
     columns. `catalog/src/audiobooks.rs:1144` is audio and leaves
     them NULL.
  4. **The re-probe.** *Proposal:* `media_files.probe_version`, 0
     for every row today.
     - The scan probes a file again when its version is below the
       current one, even if the file is unchanged, and writes the
       current version.
     - One scan of each library then re-probes it once.
     - A later change to the probe bumps the number.
  5. **R8: the probe stops blocking.**
     - Every ffprobe and the cover extraction run through
       `tokio::process`, as T1's runner does
       (`transcode/src/ffmpeg.rs::run`): stdin closed,
       `kill_on_drop`, and a time limit (*proposal:* 60 s for a
       probe). `spawn_blocking` with a limit also works.
     - A probe that runs out of time is a probe error, as a failed
       one is today.
     - This covers `scan.rs:547`, `audiobooks.rs:978` and `:1328`.
  6. **Planning** (`crates/playback`).
     - `FileFacts` gains `bit_depth`, `dv_profile` and `dv_compat`.
     - `is_ten_bit` asks for `ten_bit` when the depth is above 8. When
       the depth is unknown, today's HDR rule decides.
     - Dolby Vision with no compatible base layer needs
       `Dolby Vision` in the report's `hdr`. *Proposal:* a client
       with no report is refused it too.
     - `video_refusal` says which rule refused it, in plain words.
     - `playback.rs:1181` reads the new columns.
  - **Tests:**
    - probe unit fixtures from real ffprobe JSON:
      - 8-bit H.264 and 10-bit H.264 (High 10);
      - HEVC Main 10 with HDR10;
      - Dolby Vision 5, 7 and 8.1;
      - HLG;
      - a rotated phone clip;
      - 23.976 and 59.94 fps;
    - `decide()` rows for each;
    - a flow with a stand-in ffprobe (`PARLOUR_FFPROBE`) that prints
      those fixtures:
      - the scan stores the facts;
      - a second scan re-probes nothing;
      - a raised `probe_version` re-probes once;
      - a stand-in that hangs runs out of time and is a probe error;
      - playback-info refuses the 10-bit H.264 to a report that lacks
        H.264 in `ten_bit`.
  - **Docs:**
    - ARCHITECTURE §4 (what a device reports) and §7 (the probe);
    - STREAMING §5 item 13;
    - DECISIONS: the re-probe, the time limit, profile 5 with no
      report.
  - **Done when:** the flow passes, and a re-scan on the test
    instance fills the new columns for its video files.
  - **Depends on:** nothing.
- [x] T30 (S) **Stage B: a stall watchdog for the cache's FFmpeg
  jobs.** REVIEW-2026-12-13 R1. Proposed after T29; the owner may
  move it. *Done 2026-12-14 (D71).*
  - **Built:** `parlour_transcode::ffmpeg::run_watched`, with its
    `ProgressReader` and `StallWatch`, runs every cache job's FFmpeg
    (`ensure_job`). The limit is `REMUX_STALL`, 120 s; tests set it
    with `PlaybackState::set_remux_stall`. A stalled run fails as
    `no progress for 120 s: <stderr's last lines>`, and any failure
    now carries stderr's last three lines.
  - **Found while building:** the HLS muxer reports
    `total_size=N/A`, so for a remux only `out_time_us` moves. Speed
    can come as `1.1e+03x`. The parser's test uses FFmpeg 7.1's real
    blocks.
  - **Verified:** unit tests for the parser, the rule and the runner
    (`sh -c` stand-ins, no files); `remux_flow`'s new case on
    Postgres 17; with the stall arm taken out, the flow fails (the
    stalled remux stays `remux_running`).
  - *As written before it was built:*
  - **Why.** `ensure_job` waits on FFmpeg with no limit. A run that
    stops making progress stays `Running`, and keeps one of the three
    remux slots until a restart. The cause can be a network mount
    that stopped answering, or a decoder hung on a damaged file. With
    three stalled runs, every video remux waits in `Queued`.
  - **Build:**
    1. The remux, AAC remux and audio-copy jobs run FFmpeg with
       `-progress pipe:1 -nostats` and stdout piped.
       - A reader task reads its `key=value` blocks: `out_time_us`,
         `total_size`, `speed` and `progress`.
       - It keeps the time of the last block that moved
         `out_time_us` or `total_size`.
    2. **No movement for the stall limit** (*proposal:* 120 s):
       - kill FFmpeg;
       - mark the job `Failed("no progress for 2 minutes")` and write
         `.failed`;
       - free the slot, so the next queued job starts.

       Tests set a shorter limit through a hook, as the cache's
       `fake_disk` does.
    3. **Say why.** Keep the last three lines of stderr (stderr piped,
       as in T1's runner) and put them in the failure. Then the log
       and `.failed` say why FFmpeg stopped, not only its exit
       status.
    4. **A failure sticks for its stamp,** as any failure does. "Try
       again" gets the same answer until the file changes or the
       server restarts (T20).
  - **Not this task:**
    - a remux nobody watches any more (T12 reaps those);
    - a transcode that runs too slowly (T27).
  - **Tests:**
    - unit tests for the progress parser (whole blocks, a block cut
      in two, `progress=end`) and the stall rule (samples in, verdict
      out);
    - a case in `remux_flow`: a stand-in FFmpeg writes one progress
      block, then sleeps. With a short limit:
      - the playlist answers 500 `conversion_failed`;
      - a job queued behind it starts;
    - a mutation check: without the kill, the flow fails.
  - **Docs:** ARCHITECTURE §4 (the remux runner); STREAMING §5 item 2
    (the stall half, for cached copies); DECISIONS (the limit).
  - **Done when:** a remux whose FFmpeg stops making progress fails
    within the limit, saying why, and the next queued remux starts
    with no restart. The flow shows it, and fails with the kill taken
    out.
  - **Depends on:** nothing. T3 and T27 later use the same reader for
    transcodes.

### The original Phase 2 list (2026-11-11)

- [ ] T1 (M) Backend probing at startup: real 1 s test encodes for
  NVENC / QSV / VAAPI / software; results cached, shown in admin
  with FFmpeg version + driver
  *Software part done 2026-12-13 (D67). The hardware part, with each
  GPU's driver, is Stage C's, with T26.*
  - **The test.** `parlour-transcode` asks FFmpeg for its version,
    encoders and hardware decoders. Then each backend encodes one
    second of a generated 1080p picture and tone, and throws it away.
    A backend works only if that encode exits cleanly. It is missing
    if the build lacks one of its encoders, and failed otherwise, with
    FFmpeg's first three lines of error. There are time limits: 10 s
    for each question, 30 s for each encode.
  - **The one backend so far** is software: libx264 and AAC, encoded
    the way T3 will. The trait is now `kind`, `encoders` and
    `test_args`. T3 adds a plan's arguments, and T26 the hardware
    backends.
  - **When.** At every start, in the background, and from Test again
    on Server → Streaming. One test runs at a time. The result is kept
    in memory (`TranscodeState`); T3 asks `software_works()`.
  - **Admins only:** `GET /api/v1/admin/transcoding` and
    `POST /api/v1/admin/transcoding/probe`.
  - **The page** shows FFmpeg's version and command, and each backend
    with its result, what it tested, its time and FFmpeg's reason. It
    lists the hardware encoders FFmpeg offers, as not tested yet. It
    says Parlour doesn't convert video yet.
  - **Checked:**
    - `transcode_probe_flow`, with the real FFmpeg and with fakes
      (missing encoder, failed encode, no FFmpeg, a slow test), on a
      fresh database. It ran with the host's FFmpeg 6.1 and inside
      Debian 13 with the image's FFmpeg 7.1.6. Both pass the software
      test in about 0.3 s.
    - Unit tests for the parsers, the probe's results, the time limit
      and two waiting requests sharing one test.
    - Web unit tests for the page's wording.
  - **The hardware part** (Stage C, one vendor in each T26 PR):
    - each backend's test encode, run as the software one is;
    - the card's name and driver, each with T1's time limit, and
      parsed from captured output in unit tests:
      - NVIDIA: `nvidia-smi --query-gpu=name,driver_version
        --format=csv,noheader`. The image sets
        `NVIDIA_DRIVER_CAPABILITIES` to include `utility`, which
        provides it;
      - VAAPI and QSV: `vainfo`'s driver line;
    - Server → Streaming shows the card and driver beside each
      backend's result.
- [x] T2 (L) Decision engine v2: full plan matrix (client-reported
  capabilities (D60) × codec × network (decided by the server,
  T19) × the session's uplink share (D46) × subtitle choice) —
  pure function, table-driven tests for every row

  *Done 2026-12-14 (D72), with review M1.*
  - **Built:** `parlour_playback::plan` returns a `Decision`: the
    plan, and for a video transcode either the ladder an encoder runs
    (`VideoTranscode`) or what stops it (`Blocker`). The software
    encoder gets two rungs (`SOFTWARE`, `cut_ladder`): the start rung
    and the file's best. Playback-info passes in whether T1's software
    test passed.
  - **Refusals say what stops the conversion:** HDR (tone mapping,
    T4), no passing test encode, no picture size, or, where the
    software encoder could run it, that T3 hasn't shipped.
  - **Review M1:** `pick_audio` (language, then default, then first).
    The remux maps that stream; its address carries `&audio=<place>`
    and its stamp `:a<place>` when it isn't the first, so copies made
    before T2 are kept. Playback-info says which as
    `audio_stream_index`. A place the file lacks is a 404.
  - **Picture subtitles:** playback-info's `warnings` says when PGS,
    VobSub or DVB tracks won't be shown (web, or any remux).
  - **Not done:** network kind and the uplink share stay out of the
    plan (T6). The web player still leaves a direct-played file's
    track to the browser, and languages still match literally (`eng`
    isn't `en`) until review M2.
  - **Verified:** `the_plan_table` and three more unit tests;
    `audio_transcode_flow` (both refusals, and a two-track file whose
    profile language is the second); ten flows on Postgres 17; with
    the language step taken out of `pick_audio`, the flow fails.
  - *As written before it was built:*

  *Detailed 2026-12-13 (REVIEW-2026-12-13).* Stage B's part plans a
  video transcode where `decide()` refuses one today. The uplink share
  joins in T6, and the GPU budget in T11.
  - **Inputs** (`crates/playback`, pure):
    - `FileFacts` with T29's facts, plus every audio stream with its
      codec, language and default flag;
    - the `DeviceCaps` (a report, or the table);
    - which backends work: T1's `TranscodeState`, passed in as data;
    - the profile's `audio_lang` and its subtitle choice;
    - the network kind (T19). It stays a label until T6 gives each
      remote session its share.
  - **Output:** `PlaybackPlan` gains a video transcode:
    - T10's `Ladder::plan` for the file, cut to what the backend may
      run (software: 1–2 rungs, S-6 point 4);
    - the start rung;
    - the audio stream to carry.

    Each reason has a plain sentence for Now Playing and the player,
    never an enum name (review L10).
  - **The rules, in order.** The PR writes them as a table in the
    doc comment, as `decide()` has today:
    1. Direct play, when the container, both codecs, the bit depth
       and the HDR format all suit the client.
    2. A remux, when only the container doesn't.
    3. T22's sound conversion, when only the sound doesn't.
    4. A video transcode, when the video doesn't and a backend works.
       An HDR source, for a client that doesn't show HDR, waits for
       T4's tone mapping. *Proposal:* until then it is refused in
       plain words.
    5. Otherwise refused, saying why.

    Until T3 serves a video transcode, the server keeps refusing one,
    as it does today.
  - **The audio stream (review M1).** The profile's language, then
    the default track, then the first.
    - The remux and the transcode map that stream, so its index joins
      the cached copy's stamp.
    - It's proposed here because the plan already reads every stream.
      The owner may keep M1 separate.
  - **Picture subtitles** that a client can't show need burn-in,
    which is T5's. Until then the video plays without them, and the
    player says so.
  - **Tests:** a table-driven test for each rule. The rows cover the
    client (a report or the table), the video codec, the bit depth,
    the HDR format, the sound, whether a backend works and the
    subtitle kind. Each row names the plan and its sentence. This is
    Cross-cutting's "decision-engine tables (T2)".
  - **Docs:** ARCHITECTURE §4; DECISIONS for the HDR rule and the
    audio-stream rule.
  - **Done when:** each row of the table plans as its rule says, with
    its sentence, and the server still refuses a video transcode, in
    plain words, until T3 serves one. If M1 stays here, a remux
    carries the profile's language when the file's first track is
    another.
  - **Depends on:** T29. Blocks T3.
- [x] T3 (L, Stage B software implementation, D74) Transcode sessions: **one FFmpeg process per
  session with multiple outputs** (decode once, `split` to the
  ladder rungs, `-var_stream_map` + master playlist), never one
  process per rung; keyframe-aligned HLS/fMP4 — **6 s segments,
  2 s GOP** (`-g`/`-keyint_min` = fps×2, `-sc_threshold 0`,
  segment must start on an IDR at identical timestamps on every
  rung); seek = restart FFmpeg at the keyframe.
  *S-6 (2026-12-12):*
  - the full VOD playlist is made from the duration;
  - keyframes are forced at fixed boundaries
    (`-force_key_frames "expr:gte(t,n_forced*2)"`);
  - a restart at segment N keeps its start number and timestamps;
  - the software backend gets fewer rungs, which T11 measures.

  *T10 (2026-12-13, D68):* the ladder's plan gives each rung's size
  and cap. T3 adds the H.264 level and the playlists' `CODECS` from
  each rung's size and frame rate, decides whether the low rungs
  halve a 50 or 60 fps source, and sizes a phone video by its
  rotation flag. T29 records both facts.

  *Detailed 2026-12-13 (REVIEW-2026-12-13).* Stage B builds the
  software backend at 1–2 rungs; Stage D runs the full ladder on a
  card.
  - **A session** is one viewer's playback of one file, at one plan.
    - It holds its id, the plan, the backend, the FFmpeg child, its
      output folder, the start segment and the time of its last
      request.
    - It ends with the stopped report, a newer playback-info for the
      same device and file, or T12's reaping.
  - **How many at once.** Until T11 measures a budget, at most two
    sessions run (*proposal*), a fixed number like `MAX_REMUXES`
    (D61). A third waits, and the player says so, as for a queued
    remux. The PR checks that two run faster than real time on oryx's
    CPU, and lowers the number if they don't.
  - **The command:** one FFmpeg per session, built by the backend's
    `build_args` from the plan.
    - Input seeking to the keyframe before the start segment.
    - Decode once, `split` to each rung, and scale (`scale=W:-2`,
      D68).
    - libx264 High at the rung's level, `-preset veryfast`, capped
      quality: `-crf 23 -maxrate R -bufsize 2R` (§5 item 8).
    - Keyframes every 2 s at fixed times
      (`-force_key_frames "expr:gte(t,n_forced*2)"`,
      `-sc_threshold 0`), so every rung cuts at the same instants.
    - One AAC-LC stereo track at 48 kHz and 128 kb/s (D68), as an
      audio group every rung shares.
    - HLS fMP4 with 6 s segments, `-var_stream_map` and temp-file
      writes. The start number is the start segment.
    - `-progress pipe:1` (T30's reader). Stderr's last lines are
      kept, stdin is closed, `kill_on_drop` is set, and the full
      command is logged (ARCHITECTURE §5).
  - **The playlists are the server's, not FFmpeg's** (S-6 point 2,
    REVIEW-2026-12-11 §7.4):
    - a master playlist, with `BANDWIDTH`, `AVERAGE-BANDWIDTH`,
      `RESOLUTION`, `FRAME-RATE` and `CODECS` for each rung
      (`avc1.6400xx` from the level, `mp4a.40.2`), and the audio
      group;
    - a full VOD playlist for each rung, made from the duration:
      - every segment 6 s, but the last;
      - `EXT-X-INDEPENDENT-SEGMENTS`, `EXT-X-MAP` and
        `EXT-X-ENDLIST`.

      The whole film is listed from the start, so a seek can go
      anywhere.
  - **Segments:**
    - a segment on disk is served;
    - one not yet made, but within the window ahead of FFmpeg, is
      waited for, up to two segment durations;
    - one outside it (a seek) restarts FFmpeg at that segment.

    A restarted segment N carries the same timestamps as a segment N
    made in one run.
  - **D68's leftovers:**
    - the H.264 level and `CODECS`, from each rung's size and frame
      rate;
    - whether the low rungs halve a 50 or 60 fps source (*proposal:*
      below 720p);
    - a rotated phone video, sized by its rotation, which FFmpeg
      applies as it decodes.
  - **R9.** T1's test encode and the real one come from one recipe
    (`HwBackend`), so the test proves what runs: sound at 128 kb/s,
    not T22's 192.
  - **Output** goes to a session folder in the cache.
    - Before FFmpeg starts, `make_room` reserves the plan's total bit
      rate × the duration.
    - The folder is deleted when the session ends, until T13 makes it
      the shared cache.
  - **Web.** Playback-info answers with the master playlist's URL and
    the plan's sentence. hls.js plays it, and T24's recovery ladder
    applies. T15's buffer profile follows.
  - **Tests:**
    - golden argument lists for each plan;
    - unit tests of the playlists: durations, the last segment,
      `CODECS`, the level for each rung and frame rate;
    - a flow with the host's real FFmpeg, on a generated 60 s 1080p
      clip at 2 rungs:
      - the master playlist parses;
      - every segment starts on an IDR at N × 6 s (ffprobe);
      - a cold request for segment 7 restarts FFmpeg there;
      - the stopped report ends the session and deletes its folder;
    - a third session waits while two run, and starts when one ends
      (a stand-in FFmpeg);
    - a browser smoke test (Playwright's Chromium) that plays, seeks
      and switches rungs under throttling. The PR describes it; it
      isn't committed.
  - **Docs:**
    - ARCHITECTURE §4–§5;
    - STREAMING §2 and §5;
    - DECISIONS: the level table, the frame-rate rule, and the HDR
      refusal if T2 hasn't recorded it;
    - FLOW-TESTS, for the new flow.
  - [ ] **Verify on Sullivan's CPU:** a file the browser can't decode
    plays at 2 rungs. It starts in under 5 s cold (S-6 point 5),
    seeks in about 3 s, and two sessions stay ahead of real time.
    Lower the two-job limit if they don't.
  - [x] **Stage D:** the full ladder on a card (D191, 2026-12-29).
  - **Depends on:** T1, T2, T10, T29, and T30's progress reader.
- [x] T4 (M) HDR→SDR tone mapping order: libplacebo → vendor
  filters → CPU last resort; logged per session
  *Done 2026-12-16 (D88).* The probe tests libplacebo (its own
  Vulkan device) then zscale + `tonemap` (mobius); the first that
  passes maps HDR10, HLG and Dolby Vision over either, on the CPU
  before the split, on every backend. Profile 5 stays refused (no
  sample to check libplacebo with). The cards' own tonemap filters
  aren't used yet (R4). `tonemap_flow` checks tags and mean luma.
  - Until T4, T2 refuses an HDR source to a client that doesn't show
    HDR (T2's proposal).
  - **Build:**
    - T1's probe also lists the image's tone-mapping filters:
      `libplacebo` (Vulkan), `tonemap_cuda` or `tonemap_opencl`,
      `tonemap_vaapi`, and `zscale` with `tonemap`;
    - the plan takes the first that works for its backend;
    - HDR10 and HLG map to BT.709, as does Dolby Vision with an
      HDR10 or HLG base layer. Profile 5 has no base layer: it
      stays refused unless the PR shows that libplacebo maps it
      correctly. Check that, don't assume it.
  - **Tests:**
    - argument lists for each path;
    - a flow on a generated PQ clip (colour marked with `setparams`,
      as AGENTS.md says) checks the output is BT.709 and isn't washed
      out (mean luma within a range).
  - **Docs:** STREAMING §3; DECISIONS for the order and the profile 5
    rule.
- [x] T5 (M) Subtitle burn-in path for picture subs on clients that
  can't render them (web first) — and the UI says that's *why*
  it's transcoding
  *Done 2026-12-16 (D87).* Embedded tracks, chosen on playback-info
  (`?subtitle=`), drawn in on the CPU before the split on every
  backend (not the cards' own overlays, D87). The web player's
  "Picture subtitles" select. `burn_in_flow` checks the pixels.
  Sidecar picture tracks aren't drawn in yet.
  - **Build:**
    - the plan (T2) takes a chosen picture track (PGS, VobSub, DVB)
      that the client can't show;
    - the transcode overlays it: `overlay` in software;
      `overlay_cuda`, `overlay_vaapi` or `overlay_qsv` on a card, or
      a card's decode with a software overlay;
    - a change of subtitle restarts the session at the playhead.
  - **Tests:**
    - argument lists;
    - a flow on a clip with a PGS track checks one frame carries the
      subtitle's pixels.
  - **Docs:** ARCHITECTURE §6, and the player's reason line.
  - **Depends on:** T2, T3.
- [x] T6 (M) Caps: max concurrent transcodes (GPU-bound) and the
  **uplink budget** (D46; STREAMING.md §5 item 3); queue/wait
  behaviour.
  *Built with T11 and D82. Shares apply at planning and on each
  master request. Players holding a playlist keep it until reload.*
  - The budget is one total, from an admin setting or measured.
    The build proposes which.
  - It is divided among remote sessions. Each session's master
    playlist drops rungs above its share.
  - No per-user cap (D46). The Settings → Playback box, the plan
    input and the warning went early, in PR #84 (2026-12-12). Still
    to retire here: the `profiles` column, the profile API's field
    and the bundle field (a format change). Older bundles are still
    read.

  *Detailed 2026-12-13 (REVIEW-2026-12-13):*
  - **The budget.** *Proposal:* an admin setting for the total
    upload, on Server → Streaming, off until set. Its hint shows the
    highest bandwidth the QoE rows measured. Measuring the uplink
    itself is left out, since it takes traffic to measure.
  - **Who is remote:** a session whose network kind (T19) is tailnet
    or public.
    - **R4:** a request whose forwarded hop can't be read counts as
      remote for the budget, whatever address it resolves to.
    - **The tailnet caveat** (§5 item 3): a device at home on
      Tailscale is charged too, and its address alone can't tell.
      *Proposal:* a setting that counts the tailnet as home, off by
      default, with the trade-off in its hint.
  - **Shares:**
    - the budget is divided equally among remote sessions, again
      whenever one starts or ends;
    - a session's master playlist (T3) lists only the rungs whose
      `BANDWIDTH` fits its share, and starts at the highest of them;
    - a direct play or remux above the share becomes a transcode (an
      input to T2).
  - **Transcode limits:** at most T11's budget of transcodes at
    once. A session that has to wait gets a plain message.
  - **The cap retires** (D46, confirmed 2026-12-13):
    - drop `profiles.remote_bitrate_cap_kbps`, the profile API's field
      and the bundle field;
    - bundle format v4 leaves the field out. A v3 bundle that
      carries it is still read, and the value ignored;
    - IMPORT-EXPORT §5.3 and its format table say so.
  - **Tests:**
    - the shares as a table;
    - playlist pruning;
    - a flow with two remote sessions and one on the LAN;
    - the migration;
    - a v3 bundle with the field set imports cleanly.
  - **Docs:**
    - STREAMING §5 item 3;
    - ARCHITECTURE §3 (who is remote);
    - IMPORT-EXPORT;
    - DECISIONS: the setting, R4's rule and the tailnet rule.
  - **Depends on:** T3 (playlists to prune), T11.
- [ ] T7 (S) Truck test: **web client** from the truck on the
  public route (the D12 test vehicle), bandwidth-limited stream
  starts < 5 s, ramps up without a manual quality choice.
  Targets: about 1 s warm (from the cache or a pre-warm), under
  5 s cold (S-6).
  - **How:** the owner plays from the truck over the public route,
    or a phone hotspot, and notes the start time, rung switches and
    rebuffers. The QoE rows (T24) record the same, and the PR quotes
    them. A throttled Chromium run stands in for it between trips.
  - **Depends on:** T3, T13 (warm starts) and T15.
- [x] T8 (S) Admin playback dashboard: live sessions, backend in
  use, FFmpeg command per session (Jellyfin's good habit)
  *Done 2026-12-16 (D84): Now Playing shows each conversion's sizes,
  FFmpeg's latest speed and its command to copy; the plan, the
  backend and why, and Stop were there already. The quality pager
  pages on (`ended_at`, `session_id`).*
  - **Build:**
    - Server → Sessions gains each transcode session's plan, backend
      (and why, T27), rungs and speed (the progress reader);
    - its FFmpeg command, which an admin can copy;
    - an admin can stop a session.
  - **R6:** the QoE pager's cursor becomes the pair (`ended_at`,
    `session_id`), to match its order (`qoe.rs:336-337`). Rows with
    the same `ended_at` are then never skipped.
  - **Tests:**
    - the API's shape;
    - the pager in a flow, over rows that share one `ended_at`;
    - web unit tests for the wording.
  - **Depends on:** T3; better after T27.
- [x] T9 (M) Public-listener hardening (with D2/D3): HTTPS only,
  auth rate limits already in A1, no admin routes without auth,
  security headers; tailnet/LAN unchanged
  *Done 2026-12-16 (D86).* Headers, the router walk
  (`router_walk_flow`), the PIN limit (M10), L12 (by re-checking
  access on every request rather than a shorter life), L15 and L3
  (`catalog::fetch_guard`); CUTOVER.md "Going public".
  - **When:** before any public listener, with T19 (done) and N10's
    PIN limit (review M10).
  - **The checklist:**
    - security headers on every answer:
      - `Strict-Transport-Security`, on the public route only;
      - `Content-Security-Policy`, including `frame-ancestors`;
      - `X-Content-Type-Options`;
      - `Referrer-Policy`;
    - a test that walks the router: every `/api/v1/admin` route
      refuses a non-admin, and every route that isn't open refuses a
      request with no session;
    - the login and PIN limits, keyed on the client's address (T19);
    - shorter stream tokens, with refresh (review L12: they live
      6 h);
    - the invite race closed (review L15);
    - the private-address guard for server-side fetches (review L3),
      if it hasn't landed with P2.0-0.
  - **Docs:** a "Going public" section in CUTOVER.md; DECISIONS for
    the header values.

### Milestone 2.1 — ABR ladder + segment cache (D8/D9, research §1–§2)
- [x] T10 (S) Ladder config in `core`: data-driven rendition
  table, H.264 v1 — 360p 0.4–0.8 M, 480p 1.2–1.5 M, 540p 2 M
  (default start), 720p 3–4.5 M, 1080p 6–8 M, **one shared AAC
  stereo track (128k) across all rungs**; prune rungs above the
  source's resolution/bitrate, never upscale; 2160p only as
  DirectPlay/pre-transcode. Depends on: nothing. Blocks T11.
  *Done 2026-12-13 (D68).*
  - **The table** is `parlour_core::ladder::H264_V1`: H.264 High in
    the five rungs above, AAC-LC stereo at 128 kb/s for all of them,
    and 540p to start. A range's top is the rung's cap, and its
    bottom the least bit rate that size needs.
  - **`Ladder::plan`** gives a file the rungs that suit it:
    - the picture fitted inside each rung's box, keeping its shape,
      with even sides rounded as FFmpeg's `scale=W:-2` rounds;
    - never bigger than the source: the first box that holds it
      gives the last rung, at the source's own size;
    - each rung at least 1.2 times the pixels of the one below;
    - no rung whose least is above the file's bit rate, and each cap
      lowered to that rate. The first rung is always made.
  - **Checked:** unit tests for the table's rules, and for files from
    8K down to 176×144: wide, 4:3, portrait and odd-sized, at bit
    rates from unknown to 80 Mb/s. The sizes of 57 scaled rungs match
    FFmpeg 6.1's own rounding.
  - **Left for T3:** the H.264 level and `CODECS`, the rungs' frame
    rate, and a phone video's rotation (see T3).
- [x] T11 (M) GPU session budget + admission control: probe the
  backend's real budget (GeForce NVENC cap is **12 sessions per
  system** — a 5-rung ladder × 3 viewers = 15 and *fails*;
  QSV/VAAPI have no session cap, only throughput). Count
  sessions as Σ rungs per active session; when a new session
  would exceed budget − headroom, degrade it (fewer rungs,
  Remux, or DirectPlay) and say so in the UI — never spawn
  FFmpeg until it errors. Depends on: T1, T10.

  *Built 2026-12-16 (D81).* NVENC counts sessions (12, or
  `PARLOUR_NVENC_SESSIONS`); the others a 5 s timed encode's pixels a
  second, less 20%. Over it: fewer rungs, else 503. Not taken: falling
  back to a remux or direct play (a session reaching admission can't
  play either). Owed: the NVENC limit checked on the GeForce, and the
  measurement on the owner's hosts.

  *Detailed 2026-12-13:*
  - **The budget, by backend:**
    - NVENC on a GeForce: the driver's session limit (12 per system
      today, on D48's card), with an admin override, since drivers
      change it;
    - VAAPI and QSV: throughput only;
    - software: measured.
  - **Measuring software:** a timed encode of the ladder's rungs,
    using T1's machinery but longer than its 1 s test. It runs at
    start and on Test, and is kept with T1's result. It says how many
    rungs of each size run faster than real time.
  - **Admission** (a pure function): the active sessions' rungs, plus
    the new one's, against the budget less headroom. Over it, in
    order:
    1. fewer rungs;
    2. a remux or direct play, if the client can take one;
    3. a plain message.
  - The budget replaces T3's fixed number of sessions.
  - **Tests:** admission tables; the measurement's parser.
  - **Docs:** STREAMING §5; DECISIONS for the headroom and the
    override.
- [x] T12 (M, D76) JIT ahead-window: transcode only **~120 s ahead**
  of the playhead (20 × 6 s segments), kill-and-resume at a
  segment offset when the window is full (a SIGSTOP-paused FFmpeg
  keeps its NVENC sessions, S-6), reap idle sessions.
  The server window is deliberately separate from the client's
  buffer target. Depends on: T3, T13.

  *Built 2026-12-14 (D76).* As detailed below. Reaping idle sessions
  was already T3's (120 s, D74); T12 adds the window and the abandoned
  remux.

  *Detailed 2026-12-13:*
  - **The window** (a pure function). It takes the furthest segment
    any viewer of a ladder asked for, and the last segment made, and
    decides one of:
    - run on;
    - stop, when more than 20 segments ahead;
    - after a stop, restart at the first missing segment, when fewer
      than 10 are left ahead.

    Kill, never SIGSTOP (S-6 point 3).
  - **Reaping.** *Proposal:* a session nothing has been asked of for
    2 minutes is stopped. Its folder stays, for the cache (T13). The
    stopped report ends a session at once.
  - **Abandoned remuxes** (T20's note). *Proposal:* a remux nobody
    has asked about for 10 minutes is stopped, but only when a queued
    job wants its slot. Its folder is deleted, since an event
    playlist can't resume.
  - **Tests:**
    - the window, as a table;
    - a flow with a stand-in FFmpeg that counts its starts;
    - a test clock for the reaping.
  - **Docs:** STREAMING §5 item 7 (reaping), ARCHITECTURE §4,
    DECISIONS (the numbers).
  - **Done when:** watching a film from start to end, FFmpeg is never
    more than 20 segments ahead of the viewer, and the viewer never
    waits on it. A viewer who goes away has their FFmpeg stopped
    within the reaping time, and a remux nobody watches gives its
    slot to a queued one.
- [x] T13 (L, D75) Filesystem segment cache (**the** cache — D9, no
  Redis): layout `cache/<file_id>/<rendition>/seg-*.m4s` +
  playlists; keyed by (file, source mtime/hash,
  rendition-params hash incl. encoder-settings version);
  atomic writes (temp → rename, never serve partial output);
  Postgres cache index (size, last-accessed) with an LRU
  sweeper under D58's budget (T21's cache manager: admin-set
  size, 50 GB by default, eviction below 10% free; T21 built the
  index, `cache_entries`, and the sweeper, so segments join them), TTL for
  never-finished JIT cache, **pinning for partially-watched
  items**; single-flight lock per (file, ladder spec, start
  segment), matching T3's one process per ladder (S-6), so two
  viewers never spawn duplicate ladders; cache-aware start —
  resume encoding at the first missing segment, not from 0.
  Depends on: T3.
  Blocks T12, T14.

  *Built 2026-12-14 (D75).* As detailed below, with two differences:
  - single-flight is per run, not per (file, ladder, start segment):
    a viewer within two segments of a run's next joins it, so two
    viewers at one point share a run whatever segment each started at;
  - pinning keeps the whole ladder of a partly watched title, as T21
    pins a remux, not only the segments from the resume point.

  *Detailed 2026-12-13 (REVIEW-2026-12-13):*
  - **Layout and key:** `cache/hls/<file_id>/<ladder key>/`, with a
    folder per rung holding `init.mp4` and `seg-NNNNN.m4s`.
    - The key hashes the source stamp (size and mtime), the ladder
      table's version, the recipe's version and the backend.
    - So a copy from another encoder is never mixed in.
  - **The index:**
    - a migration adds `segments` to `cache_entries`' kind CHECK
      (`20261215000000_t21_cache.sql:23`);
    - there is one entry per ladder folder, measured as a remux folder
      is;
    - `parse_key` takes the new kind, with canonical ids only.
  - **Single-flight** per (file, ladder key, start segment), in an
    in-memory map like the remux map:
    - a second viewer within the window joins the running FFmpeg;
    - one far from it starts its own, within T3's limit (T11's
      budget, once built).
  - **Cache-aware start:** asked for segment N, FFmpeg starts at the
    first missing segment at or after N.
  - **Pinning and expiry:**
    - the segments from a partly watched item's resume point are
      pinned, as T21 pins remux copies;
    - a ladder nobody finished goes after a set time, unless pinned
      (*proposal:* 7 days).
  - **HTTP (§5 item 6, R7):**
    - segments and init files stream from disk with `Range`, a
      `Content-Length` and an immutable `Cache-Control`. It's
      `private`, since the URL carries a token;
    - playlists keep `no-cache`;
    - the remux route serves the same way. A 4K remux's segment is
      then no longer read whole into memory.
  - **R5:** every job that writes into the cache takes the same claim
    on its folder before it writes: remuxes, audio copies and
    segments. The sweep then can't delete a folder that a job is
    starting in.
  - **Tests:**
    - units: the key and layout; the plan with segment folders; the
      single-flight map;
    - a flow:
      - two viewers share one FFmpeg (a stand-in counts its starts);
      - a restart resumes at the first missing segment;
      - a sweep never deletes a busy ladder;
      - a `Range` request answers 206;
      - an audio copy started during a sweep completes.
  - **Docs:** STREAMING §5 items 5–6, ARCHITECTURE §4, DECISIONS
    (the key, the expiry, pinning).
  - **Done when:** a title played again, by the same viewer or
    another, comes from the cache as far as its ladder was made, and
    FFmpeg starts only at the first missing segment. The sweep keeps
    the cache within its budget and never deletes a ladder in use.
    Every segment, a remux's included, streams from disk with
    `Range`.
- [x] T14 (M) Pre-transcode jobs: Postgres-queued background
  full-ladder encodes for popular / recently-added /
  partially-watched items, off-peak; output lands in the T13
  cache so playback is then pure file serving. Depends on:
  T11, T13.
  *Done 2026-12-17 (D89).* Off until `PARLOUR_PRETRANSCODE_UTC`
  (UTC hours, e.g. `23-05`) is set: one `pretranscode` job per window
  converts partly watched, next-up and week-old items' full ladders,
  one at a time on an idle converter, within T11's budget and under
  90% of the cache size. A viewer takes the capacity back. The window
  is set in the environment, not yet on Server → Streaming.
  `tonemap_flow` plays a prepared ladder with the encoder removed.
  - **Build:** a job kind, queued in an admin-set window, for items
    recently added, partly watched or next up. It stays within T11's
    budget and under the cache budget's high mark.
  - **Tests:** the choice of items, as a pure function; a flow on a
    generated clip.
- [x] T15 (M) Web player ABR profile — **the primary test
  vehicle (D12)**: hls.js `maxBufferLength 90`,
  `maxMaxBufferLength 120`, `maxBufferSize` **250 MB** (the
  60 MB default silently caps a 90 s buffer at high rungs),
  `backBufferLength 30`, EWMA VoD defaults (fast 3.0 / slow
  9.0 — do not copy blog values), `abrEwmaDefaultEstimate`
  ~2 Mbps on Wi-Fi / ~730 kbps on cellular, fragment retry 6,
  fatal-error recovery (`NETWORK_ERROR → startLoad`,
  `MEDIA_ERROR → recoverMediaError`); QoE logging (startup ms,
  rebuffers, rung switches, buffer health) posted with the P4
  stopped report. Pin the hls.js version and re-check defaults
  against *its* docs (R9). Depends on: T10 (ladder to play).
  *2026-12-12:* the recovery ladder and QoE logging move to T24
  (Stage A). The start estimate seeds from the device's last
  measured bandwidth, since Safari and Firefox don't report the
  connection type (S-7). *Done in T24 (D65):* the pin (1.7.4), the
  ladder, QoE, the seed, and the two caps (`capLevelToPlayerSize`,
  `capLevelOnFPSDrop`). Against 1.7.4, EWMA 3/9 and the segment's 6
  retries are already the defaults. What is left for T15 is the
  buffer profile (90 s, 250 MB, 30 s behind), once T3 plays T10's
  ladder. *Done 2026-12-16 (D85): `vodHlsConfig` sets it; a throttled
  Chromium run started at 360p, rose to 720p at 8 Mbit/s and fell to
  180p at 0.9 Mbit/s with no rebuffer.*
  - **Tests:**
    - web unit tests for the profile's numbers;
    - a throttled Chromium run (Playwright, with CDP's network
      conditions) that sees the start rung, a switch up, and a switch
      down instead of a rebuffer. The PR reports it.
- [x] T16 web implementation (D92): open `/?tv=1` for remote navigation,
  larger controls and smaller HLS buffers. `/?tv=0` restores desktop defaults.
- [ ] T16 Ember verification ([hardware checklist](docs/HARDWARE-CHECKS.md)): spatial/D-pad navigation +
  visible focus in the SvelteKit UI, 10-foot layout/large type,
  small `backBufferLength` + byte caps for TV-class memory;
  test on the actual Ember TV's built-in browser and record
  whether MSE/hls.js are viable there — that result, not a
  guess, gates the native TV timeline. Depends on: T15.
- [x] T17 (S) HEVC as an *additional* ladder for clients that
  report hardware HEVC (Apple/TV) — never the only ladder
  (browser support is hardware-fragmented; an HEVC-only web
  ladder black-screens some clients). AV1 is an offline
  pre-transcode experiment only — live AV1 JIT is oversold.
  Parked behind T10–T15 working.
  *Done 2026-12-17 (D91).* Software encodes add tested x265 variants
  after H.264 when the client reports efficient HEVC playback and
  the budget allows it. Hardware encoders still produce H.264 only.
  *2026-12-29 (D191):* an NVIDIA card makes the whole ladder in HEVC for
  such a client, and in H.264 for any other.
- **Done when (2.1):** on a throttled connection the web player
  starts at a low rung in ~1 s, ramps to the best rung the
  connection sustains, drops a rung instead of rebuffering when
  the connection dips, and a resumed title plays from cache
  with zero GPU use.

## Phase 3 — Android phone, then TV flavour (`clients/android`, D12)

*2026-12-12, D56:* the phone apps are one Kotlin Multiplatform app
with shared Compose Multiplatform screens if KMP0's spike passes.
If it fails, they share the logic and have native screens. Phases 3
and 6 become one phase. The N tasks below stay as its Android side,
and N8 stays the Fire TV flavour. D49 puts this after Phase 2's
streaming stages. D57 sets profile switching (N10).

- [ ] KMP0 (L, two weeks) **Kotlin Multiplatform spike (D56).**
  Option B on both phones: shared logic and Compose Multiplatform
  screens. Go/no-go checks:
  - iOS playback;
  - background audio and lock-screen controls on both phones;
  - the CarPlay / Android Auto path;
  - Home and the audiobook player on both phones;
  - scroll performance on the oldest iPhone in the household;
  - VoiceOver on Home and the player.

  The report gives pass or fail per check. It proposes B, A (shared
  logic, native screens), or A for iOS only. Generate the Kotlin
  models from a server API spec rather than by hand
  (REVIEW-2026-12-11 §7.5); writing the spec is a server task.
  Depends on: N10, N11.
  - [x] Generated shelf models, shared screens and iOS simulator audio
    ([spike report](clients/spike/README.md)). Device gates remain open.
  - [x] Build and verify the Android SDK 35 debug APK. Phone playback pending.
  - [x] Build Android Auto and CarPlay browsing prototypes for the sample book.
  - [ ] Verify car displays, both locked phones, VoiceOver and scrolling on the oldest household iPhone.
- [x] N10 (M) **"Who's watching?" on devices (D57).**
  - Bearer routes list the account's profiles and select one,
    re-pinning the device token to it. A protected profile needs
    its PIN.
  - PIN attempts are rate-limited in the check the web shares. That
    closes review M10, and it can ship first on its own. *T9
    (2026-12-16) limited the web's PIN check (`select_profile`, keys
    `pin:<profile>` and `pin-ip:<address>`); the device route should
    use the same keys.*
  - Device tokens stay hashed, revocable and never admin.

  Flow test: switching works, wrong PINs hit the limit, and the
  token's profile changes.
- [x] N11 (S) **Server identity for failover** (REVIEW-2026-12-11
  §7.1). A public, stable `server_id` in the identity route, and a
  bearer route for the server's addresses, so N1's LAN → Tailscale
  → public entries know they're one server.
- [x] N1 (M) Kotlin/Media3 skeleton: server list with multi-address
  entries tried in order LAN → Tailscale → public, failover at
  playback start / on fatal network error (restart at position
  on the new origin), one login; client sends a capability
  profile at session start (codecs, max resolution) so the
  server can pick ladder/DirectPlay
  - [x] Generate N11 models and test address priority, identity matching
    and failed-origin exclusion in shared Kotlin. HTTPS only (D94).
- [x] N2 (M) **Phone UI first** (Compose): browse, search, detail,
  profile picker; TV UI is N8, a flavour of this app, not a
  second app
- [x] N3 (M) Player: Media3 with native PGS/picture-subtitle
  rendering, audio/subtitle pickers, resume + reporting (P4 shape)
  - [ ] N4 device check: direct MKV with embedded PGS, alternate audio,
    HLS, resume and Wi-Fi to cellular failover ([steps](clients/README.md)).
- [x] N7 (M) Media3 ABR profile (D95, research §1.5):
  `DefaultLoadControl` min 50 s / max 120 s buffer,
  bufferForPlayback 2.5 s / after-rebuffer 5 s (large *target*,
  fast *start* — don't conflate them),
  `prioritizeTimeOverSizeThresholds(true)` or an explicit
  ~200 MB byte target so the byte cap doesn't override the time
  target; `DefaultTrackSelector` caps (max video size,
  data-saver bitrate cap on cellular); keep the default
  AdaptiveTrackSelection/bandwidth meter — tune parameters,
  don't fork the ABR. Depends on: T10.
- [ ] N4 (S) Sideload install on the owner's phone + living-room /
  road soak test vs the Emby app it replaces (adb install; no
  store needed for household use)
- [x] N8 (L) TV flavour (D96) — **R7 confirmed Fire OS 8.1.8.5 (2026-11-11)**:
  `LEANBACK_LAUNCHER` flavour, 320×180 banner, Compose-for-TV
  rows, D-pad-first navigation with visible focus (the focus
  work, not playback, is the bulk of this), byte-capped buffers
  for 1–2 GB RAM TV hardware. Depends on: N1–N3, N7, R7.
  - [ ] N8 device check: [sideload on the owner's Fire TV](clients/README.md#fire-tv-n8),
    check remote navigation, playback and memory during a full episode.
- [ ] N9 (—) **PARKED — Vega/Kepler TV app.** Separate project
  (React Native + Vega SDK, `.vpkg`, W3C MSE player with
  Shaka/hls.js, dev-install via Vega CLI — no adb, no APKs,
  cleartext-LAN needs explicit config). Starts only if a Vega
  device is actually owned (D12). Do not estimate it as a port.
- [ ] N5 Verify Android and Fire TV on household devices over Tailscale
  through Princess to Oryx. Store distribution is out of scope.
- [ ] N6 (S) Optional later: offline downloads in the **phone**
  build only (truck use); TV build stays streaming-only.
  Audiobooks and podcasts are done (S6). Films and shows: S4.

## Phase 4 — Recommendations + requests + integrations (`integrations`, `discord`)

### Recommendations (D10, research §3)

*2026-12-12:* the design is `docs/RECOMMENDATIONS.md`. D50 settled
three things:
- explicit feedback (REC6);
- strictly separate profiles;
- D10 for v1.

D49 puts this after Phase 2's streaming stages. The weights below
are the plan's, and REC7 tunes them.

- [x] REC1 (M) TMDB edges cache (D97): per catalog item, fetch +
  persist `/recommendations` and `/similar` (movie + TV
  endpoints; recommendations weighted above similar), plus
  trending (day/week) snapshots; weekly refresh job. Never call
  TMDB per page render. Depends on: MD1.
  *R0 (2026-12-12):* keywords and `vote_count` come through the
  same details call (`append_to_response` gains
  `keywords,recommendations,similar`), with a backfill job.
- [x] REC2 (M) Affinity profiles (D97): per `profile_id`, aggregate
  genre/person/keyword affinity from watch events — completed
  (≥85%) **+3**, favourite **+3**, rewatch **+2**, partial
  (20–85%) **+1**, abandoned (<20% after ≥5 min, idle 14 days) **−2**,
  dismissed/not-interested **−5** — with recency decay
  `0.5^(age_days/180)`; recomputed nightly + on watch events.
  Profiles strictly separate (D50). REC6's explicit signals add
  thumbs up +3, thumbs down −5, and "Not interested" −5 with the
  title excluded. Depends on: P4 reporting being
  accurate (completion % is an input, not just UX).
- [x] REC3 (L) Scoring v1 in SQL (D98): candidate score = 3.0·genre
  affinity + 2.0·people affinity + 1.0·keyword affinity +
  2.5·TMDB-edge signal (capped) + 0.5·quality prior
  (vote average × log vote count; RECOMMENDATIONS.md §3.3
  proposes a Bayesian average instead, using REC1's `vote_count`),
  plus 0.5·in-library boost;
  exclude watched/dismissed; materialised per-profile scores
  refreshed by job; row APIs: Because-you-watched,
  More-like-this, Top-picks, Trending. Depends on: REC1, REC2.
- [x] REC4 (M) Recs UI rows in the web UI: every personalised
  row names its seed ("Because you watched X"); item pages show
  shared genre/people chips; **kids profiles get a hard
  certification filter inside the query**, not UI hiding;
  cold-start profiles fall back to onboarding genre picks +
  trending/top-rated — never fake personalisation. Depends
  on: REC3.
- [x] REC5 (S) Discover page: TMDB trending/popular + rec-driven
  not-in-library titles, clearly global (not personalised),
  each with a Request button into I2. Depends on: REC1, I2.
- [x] REC6 (M) **Feedback controls (D50 (a), D99).**
  - Thumbs up, thumbs down and "Not interested" on item pages and
    tiles, per profile: the `profile_feedback` table, and
    `PUT`/`DELETE /api/v1/items/{id}/feedback`.
  - "Not interested" hides the title from that profile's
    recommendations until cleared on the item page.
  - Feedback stays local to the server and profile (D99).

  Feeds REC2. Depends on: nothing else.
- [x] REC7 (M) **Evaluation and tuning** (the plan's R4, D100).
  Impressions, the offline checks and safety tests of
  RECOMMENDATIONS.md §7, an admin view, and weight tuning. Depends
  on: REC3, REC4.

### Requests + *arr (D11, research §4)
- [x] I1 (M) *arr connections (lookup, add and search ship with I2): Sonarr + Radarr (`/api/v3`,
  `X-Api-Key` header; lookup by `tvdb:`/`tmdb:` term, root
  folders + quality profiles discovered for the admin mapping
  UI, add + search commands), Lidarr (`/api/v1`, MusicBrainz —
  later), qBittorrent WebUI — credentials encrypted in DB,
  admin-only, **Test connection hits `GET /system/status`** and
  verifies the instance's own API shape before anything else.
  Prowlarr: read-only health only (D11).
- [x] I2 (L) Requests in Parlour (D102, [setup and use](docs/REQUESTS.md)):
  search (TMDB) → already-in-library check → request (movies
  whole; **TV partial-season** — selected seasons only) →
  states pending / approved / declined / processing /
  available / failed / no-releases → admin approval or
  per-user auto-approve + **quotas** (per-user movie/TV-season
  limits per window) → dispatch: existence pre-check first
  (`GET /movie?tmdbId=`, `GET /series?tvdbId=`), add with
  `monitored` + `searchForMissingEpisodes`/`searchForMovie`,
  **an add that returns 400/422 "already added" is idempotent
  success, not an error**; `hasFile` = already available, never
  dispatch; no-releases is a real state with scheduled retry,
  not an eternal "processing"; stuck queue items surface their
  reason with a blocklist-and-research action
  (`DELETE /queue/{id}?removeFromClient=true&blocklist=true`
  + new search). Send no free-text Radarr tags (D102).
- [x] I6 (M) *arr webhook receiver: authenticated endpoint for
  Sonarr/Radarr Connect webhooks — On Import + On Upgrade flip
  the request to available, trigger a targeted scan, and
  notify the requester; On Grab / Download Failure update
  status. **Plus startup reconciliation**: poll queue/history
  for active requests on boot (webhooks get missed while
  Parlour is down). Depends on: I2.
- [x] I7 (S) Request status poller: interval poll of
  `/queue` + `/history` for active requests between webhooks;
  surfaces `trackedDownloadStatus` warnings in the UI.
  Depends on: I2.
- [x] I3 (M) Books flow (D104, [setup](docs/REQUESTS.md#books)): no *arr app exists (Readarr retired) —
  Prowlarr search → qBittorrent → library folder, tracked as a
  request like everything else
- [x] I4 (M) [Discord bot](docs/REQUESTS.md#discord) in-binary (feature flag, D105): `/request`,
  `/library`, `/downloads`, `/queue` speaking to the same request
  service — retires discordarr + shelfmark when it covers them
- [ ] I5 (S) Decommission checklist: Emby off, discordarr/shelfmark
  retired only after a clean month on Parlour requests

## Phase 5 — Compatibility APIs (only if still wanted)
- [ ] X1 (L) Jellyfin surface over the same catalog:
  `AuthenticateByName`, `Items`, `PlaybackInfo`, Sessions
  Playing/Progress/Stopped, UserData writes — enough for mature
  third-party clients; a view, never a second catalog
- [ ] X2 (L) **CANCELLED 2026-11-24 by D26 — never built** (no
  ABS-compat bridge; Parlour's own clients instead). Original:
  Audiobookshelf surface: libraries/items/progress in
  ABS shape so ABS apps work before Parlour grows native
  audiobook support. **2026-11-23:** native audiobooks are now
  Phase 10; whether X2 is built at all (bridge, permanent, or
  never) is the open **D26**. Nothing ABS-shaped exists today.
- [ ] X3 (S) Decide with real usage: keep, freeze, or delete —
  compat that nobody uses gets deleted, not maintained

## Phase 6 — iOS (`clients/ios`, D12 — after Android)

*2026-12-12, D56:* folded into Phase 3's Kotlin Multiplatform app.
iOS shares that codebase, and AVPlayer stays the iOS player behind
the shared screens. The S tasks below stay as the iOS checklist.

- [x] S1 (M) Swift/AVPlayer app: same server entries + login,
  browse, play with reporting; subtitles via HLS/WebVTT.
  HLS-only platform — the T10 ladder serves it unchanged.
  - [x] [Simulator host](clients/README.md#ios-s1), HTTPS device login, profile PIN and Home lists.
  - [x] Saved server entries, origin fallback, library navigation, AVPlayer playback, reporting and subtitles.
- [x] S3 (S) AVPlayer caps (the *only* ABR control Apple
  exposes — the algorithm itself is opaque, don't try to
  replace it): `preferredPeakBitRate` per network kind
  (+ `preferredPeakBitRateForExpensiveNetworks` ~1.5 Mbps),
  `preferredForwardBufferDuration` ~60 s if testing shows the
  default under-buffers on cellular,
  `automaticallyWaitsToMinimizeStalling = true` for VoD.
  [Network check](clients/README.md#ios-network-check-s3): keep automatic buffering pending cellular evidence.
- [ ] S2 (S) Household TestFlight checks. Builds expire after 90 days.
  *2026-12-21, D106:* internal TestFlight only. No App Store
  listing, external testers or App Review; servers stay on the
  tailnet.
  - [x] [Device archive and internal TestFlight checklist](clients/ios/README.md)
    and [privacy draft](docs/PHONE-PRIVACY.md).
  - [x] App registered as Parlour Client (`com.nuniesmith.parlour`, iPhone
    and iPad); build 1 uploaded 2026-12-20 to the internal Household group
    and installed on the owner's iPhone. Testing uses parlour.7gram.xyz; the
    separate review server was retired 2026-12-21.
  - [x] Move window creation to `PhoneScene` after build 1's iOS 27 launch crash.
  - [x] Build 2 launched and connected on the owner's iPhone. This covers
    neither later playback changes nor iPad testing.
  - [x] Default bare iOS server names to HTTPS and skip selection for a single PIN-free profile.
  - [x] Show horizontal iOS Home shelves with posters and fallback covers.
  - [x] Add main-branch internal TestFlight workflow (clients/ios/README.md).
  - [x] Configure GitHub's testflight environment and confirm the first CI upload reaches Household (build 5).
  - [x] Carry the stream token on every HLS playlist address; build 5 failed every
    play because segments resolved without it (401).
  - [x] Build with the iOS 27 SDK before April 2027 (ITMS-90725). The
    TestFlight workflow runs on the `xcode-27` image, selects Xcode 27.2,
    and fails if the SDK or the archive's `DTSDKName` is older than 27.
  - [ ] Owner's iPhone and iPad pass the What to Test list; replacement
    build reminder for about 2027-03-05 (build 1 expires about 2027-03-20).
- [ ] S5 (L) **Mirror the web UI in the phone apps (D120).** One PR per
  part; each iOS merge uploads a TestFlight build.
  - [x] Admin on iOS: the web's admin pages inside the app, with
    confirmations and file downloads.
  - [x] Admin on Android phones: the same screen (D120). Fire TV leaves it
    out, because the web's admin pages need a touch screen.
  - [ ] Check Server admin on an Android phone: the steps are in
    `clients/README.md`.
  - [x] Tabs, one Settings page with the server's pages for admins, library
    tiles and wide Continue watching pictures, on iOS and Android phones (D162).
  - [x] Library pages with watched ticks, counts of episodes left and a letter
    index, and seasons with stills, on the web and in every app (D163).
  - [x] A show's page plays the next unwatched episode, and Play says Resume
    where there is a place to go back to, on the web and in every app.
  - [x] An On now row on Home with the channels' programmes, on the web and in
    every app (D164).
  - [x] Film and show pages with their wide picture and one row of marks, marking
    a whole show or season, and a favourites filter, on the web and in every app;
    rows that run to the screen's edge on phones (D165).
  - [x] Pictures sent at the size they are shown, and kept between runs, on the
    web and in every app (D166).
  - [x] Home alike on the web and in every app: library tiles with a picture and
    a count, headings that open their page, the profile's picture, and pulling
    down to load it again (D167).
  - [x] Every page compared across the web and the apps, and laid out and worded
    the same (D168).
  - [ ] Check the tabs and Settings on an iPhone and an Android phone: the steps
    are in `clients/README.md`.
  - [x] Find on iOS: search for titles, episodes and people, library
    poster grids with sorting and an unwatched filter, fuller details.
  - [x] Filters on iOS: genre, rating, year, and movies or series where a
    library has both (D127).
  - [x] Find on Android and Fire TV: the same search, grids, filters and
    details. Channels and stations join search with their screens.
  - [ ] Check search and browsing on an Android phone and a Fire TV: the
    steps are in `clients/README.md`.
  - [x] Player on iOS: skip intro and credits, next episode, "Still
    watching?", audio choice, captions during playback, picture-in-picture
    (D121).
  - [x] Player on Android and Fire TV: the same, on the shared rules in
    `PlayerGuide.kt`. Picture-in-picture is on phones only (D128).
  - [ ] Check the player on an Android phone and a Fire TV: the steps are in
    `clients/README.md`.
  - [x] Audiobooks on iOS: shelves, search, the book page, and a player
    with chapters, bookmarks, speed, sleep timer, background play and
    lock-screen controls. Listening and video share one app (D122).
  - [x] Podcasts on iOS: shows, episodes with notes and chapters, played
    marks, and the audiobook player (D123).
  - [x] Playlists and collections on iOS: make, rename, delete, reorder and
    fill playlists of books or episodes; read collections. Changing
    collections stays in Server admin, because device tokens are never admin.
  - [x] Series, authors and listening stats on iOS: both lists with search,
    their pages, links from a book, and "Your listening" with totals, the
    last 14 days and history.
  - [x] Audiobooks on Android and Fire TV: the same shelves, search, book
    page and player, with notification and headset controls (D129).
  - [ ] Check audiobooks on an Android phone and a Fire TV: the steps are in
    `clients/README.md`.
  - [x] Podcasts on Android and Fire TV: shows, episodes with notes and
    chapters, played marks, and shows in search (D123).
  - [ ] Check podcasts on an Android phone and a Fire TV: the steps are in
    `clients/README.md`.
  - [x] Playlists and collections on Android and Fire TV: make, rename,
    delete, reorder and fill playlists; read collections.
  - [ ] Check playlists on an Android phone and a Fire TV: the steps are in
    `clients/README.md`.
  - [x] Series, authors and listening stats on Android and Fire TV: the same
    lists, pages, links from a book, and "Your listening".
  - [ ] Check series, authors and "Your listening" on an Android phone and a
    Fire TV: the steps are in `clients/README.md`.
  - [x] Personal on iOS: watched and favourite marks, ratings,
    recommendations, "More like this", genre picks, and the profile's
    preferences with its Home rows. The PIN stays on the web (D124).
  - [x] Personal on Android and Fire TV: the same marks, ratings,
    recommendations, genre picks and Preferences (D124).
  - [ ] Check them on an Android phone and a Fire TV: the steps are in
    `clients/README.md`.
  - [x] Requests on iOS: Discover, asking for films, seasons and books,
    their progress, and "Available" on Home. Admins approve in the web's
    Requests page, inside the app (D125).
  - [x] Requests on Android and Fire TV: the same Discover, asking, progress
    and "Available" on Home. Admins approve on phones only (D125).
  - [ ] Check them on an Android phone and a Fire TV: the steps are in
    `clients/README.md`.
  - [x] Live on iOS: Live TV channels, the guide, programme pages, channel
    up and down, radio with favourites and background play, and both in
    search (D126).
  - [x] Live on Android and Fire TV: the same channels, guide, programme
    pages, radio and search. The device checks its own decoders (D130).
  - [ ] Check it on an Android phone and a Fire TV: the steps are in
    `clients/README.md`.
  - [x] Podcast transcripts, transcript search and support links on iOS.
  - [x] The same on Android and Fire TV. A TV shows the support links'
    addresses, because it has no browser to open them in.
  - [ ] Check transcripts on an Android phone and a Fire TV: the steps are in
    `clients/README.md`.
- [ ] S6 (M) **Offline listening in the phone apps (D135).**
  - [x] iOS: download audiobooks and podcast episodes, a Downloads page,
    playing without the server, and sending the place and the listens later.
  - [ ] Check on the owner's iPhone: download on mobile data and with the
    phone locked, then listen in flight mode. Steps in `clients/README.md`.
  - [x] The same on Android phones (D136). Fire TV leaves it out.
  - [ ] Check downloads on an Android phone: the steps are in
    `clients/README.md`.
  - [x] Any podcast episode can be kept: the server downloads it first. Admins
    can turn that off per account under Server → Users (D140).
- [ ] S4 (L) Offline downloads of films and shows, on phones only.
  - Design accepted 2026-12-24 (D141): `docs/OFFLINE-VIDEO.md`. One MP4 file
    fetched like an audiobook, in place of `AVAssetDownloadTask`.
  - [x] Server: the manifest, originals and quick copies.
  - [x] Server: places reached offline in films and episodes (D142).
  - [x] iPhone: Download on films and episodes (D143).
  - [ ] Check film downloads on an iPhone: the steps are in
    `clients/README.md`.
  - [x] Measure real conversions on the server that runs Parlour: 16 to 26
    times playing speed on Oryx's card (`docs/OFFLINE-VIDEO.md`).
  - [x] Server: conversions, one at a time, giving way to viewers (D146).
  - [x] Android phones: Download on films and episodes (D144).
  - [ ] Check film downloads on an Android phone: the steps are in
    `clients/README.md`.
  - [x] "Download next 3 episodes" on a show's page (D145).
- [ ] S7 (L) **Close the gaps between the web and the apps**
  ([review](docs/PLATFORMS.md)).
  - [x] G1: speed, sleep timer and media keys on the web's book and episode
    pages.
  - [x] G2: thumbnails while scrubbing, on Android and Fire TV. An iPhone moves
    the video itself (D148).
  - [ ] Check them on an Android phone and a Fire TV: the steps are in
    `clients/README.md`.
  - [x] G3: recent searches in the apps.
  - [ ] G4: music ([how it works](docs/MUSIC.md), D147).
    - [x] Server: scan, albums, artists, genres, tracks, plays, likes, search.
    - [x] Web: albums, artists, songs, search, and a player with a queue.
    - [x] iPhone and iPad.
    - [ ] Check music on an iPhone: the steps are in `clients/README.md`.
    - [x] Android phones and Fire TV.
    - [ ] Check music on an Android phone and a Fire TV: the steps are in
      `clients/README.md`.
    - [x] Songs in playlists, on the server and the web.
    - [x] Songs in playlists, in the apps.
    - [x] Albums kept on an iPhone or an Android phone (D149).
    - [ ] Check a kept album on both phones, a FLAC one among them: the steps
      are in `clients/README.md`.
    - [x] No gap between songs in the apps (D150).
    - [ ] Listen for it on real phones and a Fire TV: the steps are in
      `clients/README.md`.
    - [ ] Scan the household's own music on Oryx and look through the albums.
    - [x] Songs play equally loud, everywhere (D152).
    - [ ] Listen for it on Oryx once the **Song loudness** job is done: shuffle
      old and new albums together.
    - [x] Lyrics from `.lrc` files and tags, everywhere (D153).
    - [ ] Read some of the household's own on a phone and a Fire TV: the steps
      are in `clients/README.md`.
  - [x] G5: suggestions on Fire TV's own home screen: dropped, 2026-12-25.
    Amazon no longer takes them from an app like this (`docs/PLATFORMS.md`).
  - [x] G6: live channels a player can't decode are converted (D151).
    - [ ] Watch an MPEG-2, an HEVC and a Dolby channel on Oryx, where the
      graphics card converts them, on the web and on a phone.
  - [x] G7: radio stations that send Opus, Vorbis or FLAC (D151).
  - [x] G8: buttons in the phone apps that open the web's page for changing a
    collection (D120).
  - [ ] Later: an Apple TV app. The owner has no Apple TV to check it on yet.
    JetBrains ships no Apple TV version of the toolkit our screens use
    ([request open](https://youtrack.jetbrains.com/issue/CMP-5686)), so it needs
    either an unofficial fork or every screen written again in Swift.
  - [ ] Maybe later: recording live TV. The owner skipped it on 2026-12-25;
    the [design](docs/RECORDING.md) is kept, and D42 (e) stands.

---

## Phase 7 — Web UI: Emby-style shell, dashboard & sessions (`web/`, `server`, D13)

Spec: `docs/WEBUI-EMBY-NOTES.md` — read it first; it has the
screenshot analysis, the current-UI inventory, and the gap
table this phase closes. Presentation + light server support;
does NOT depend on Phase 2 transcoding.

- [x] UI1 (L) **Sidebar shell**: left sidebar with collapsible
  sections (Libraries · Web Settings · `<profile>`
  Preferences · Server, admins only), active-item pill,
  search box in the sidebar, top bar with back/title +
  account actions; drawer under 1024 px; keep Parlour
  tokens + focus states; usable in the TV's browser.
- [x] UI2 (M) **Server Dashboard page** (`/admin` landing):
  server name, version (`/api/v1/version`), listener port,
  DB status, the LAN / tailnet / public URLs from server
  config with copy buttons, job-queue snapshot, restart /
  power actions where the server honestly supports them.
- [x] UI3 (L) **Now Playing session cards**: extend the P8
  session payload server-side (playback plan per stream:
  source → mode + reason; client app/device, user+profile,
  source IP/protocol, position/duration) and render Emby-
  anatomy cards (poster, S/E line, progress bar, stream
  block, controls: stop session; pause = revoke + stop in
  v1, noted as such). Poll ~5 s; quiet empty state.
- [x] UI4 (M) **Activity feed**: `activity` table + writes at
  login, playback start/stop, scan/import completion, user/
  invite admin actions; Dashboard feed + full page; 90-day
  retention job.
- [x] UI5 (M) **Notices / Alerts**: server notices model fed
  by failed jobs, metadata-review backlog, disk-space check,
  config-changed-restart flag; Dashboard banner + right-rail
  Alerts list with icons + timestamps; dismiss per admin.
- [x] UI6 (L) **Admin IA re-org**: the one tabbed `/admin`
  page becomes the sidebar Server tree: Dashboard, General,
  Users (users + invites + access), Library (libraries,
  paths, scans, Emby import), Metadata (review queue),
  Sessions (UI3), Jobs (run-now where supported, error
  detail), Import/Export (XFER8 lands here). All deep-
  linkable under `/admin/...`; old tab URLs redirect.
- [x] UI7 (M) **Preferences IA re-org**: Settings splits into
  Display, Home Screen (rail visibility/order), Playback
  (SEG5/SEG6 prefs live here), Subtitles, Profile, Account.
- [x] UI8 (S) **Home parity bits**: library tile row +
  per-library Latest rails alongside the existing
  Continue Watching / Next Up / Recently Added rails.
- [x] UI9 (S) Search affordances: `/` keyboard shortcut
  focuses search from anywhere; recent searches per profile.
- [x] UI10 (M) **Account self-service**: change-username
  endpoint (case-insensitive unique, current password
  required, existing sessions survive) + Account page UI;
  admins can rename users too.
- [x] UI11 (S) **Visual QA pass**: screenshot checklist
  against `docs/WEBUI-EMBY-NOTES.md` §1 (shell, dashboard,
  session card, rails) at desktop + phone widths; fix
  spacing/anatomy drift; empty states everywhere.
- **Done when:** an Emby user can sit down and find
  everything where Emby taught them to look — dashboard,
  sessions with explained stream decisions, users, libraries,
  jobs — without a tour; Parlour branding throughout.

## Phase 8 — Import/export & sidecar metadata (`server`, `catalog`, `jobs`, `db`, D14)

- [x] XFER1 (M) **Bundle format spec**: versioned
  `parlour-export v1` (zip): `manifest.json` (format +
  server versions, export time), `users.json` (username,
  is_admin, password + PIN **hashes** — hashes leave the
  server only behind an explicit admin confirm with a
  warning), `profiles.json` (+ prefs), `libraries.json`
  (definitions, paths, access grants by username),
  `catalog.json` (items keyed by library + stable_key, with
  provider ids, genres, people, ratings, segments),
  `user_data.json` (per username+profile: positions,
  played, favourites, play counts, last played). Settings
  secrets (API keys, stream secret) are **never** exported.
  Written up in `docs/IMPORT-EXPORT.md` as part of this task.
  **D25 decided 2026-11-24 — unblocked:** the bundle also
  carries each profile's **recent searches** (next to its
  prefs) and the **Activity feed** (keyed by username /
  stable_key, not ids); hashes may sit in the plain,
  unencrypted zip (the admin confirm + warning stays). Audio
  tables weren't in D25: propose `book_progress` under
  `user_data` in the spec and get the owner's yes.
  *Done 2026-11-24, per D14/D25:* spec `docs/IMPORT-EXPORT.md`;
  format in `crates/server/src/bundle/` — the six documents'
  types, `BundleWriter` / `BundleReader` (plain zip, documents
  deflated, optional `artwork/<sha256>.<ext>` stored and
  hash-checked) and `Bundle::problems()` (unique keys, the
  database's CHECKs, every reference between documents
  resolved; writer and reader refuse an inconsistent bundle).
  Strict: unknown fields are errors, and the format version is
  checked before anything else is parsed. Hashes are all or
  nothing: absent unless confirmed, PIN hashes in `users.json`
  by profile name, `has_pin` always. Activity `detail` travels
  verbatim (sign-in IPs and old ids included). `coverage.rs`
  places every column of the 26 tables — 13 carried — and the
  ignored `bundle_schema_flow` checks it, and the mirrored
  CHECK sets, against a freshly migrated database. Fixtures:
  `crates/server/tests/fixtures/bundle-v1/`. **Still open:**
  the audio proposal (`book_progress` under `user_data.json`
  as `books[]`, `book_chapters` not carried) awaits the
  owner's yes — format v1 carries neither until then; eleven
  readings of D14/D25 are listed for veto in the spec's §10.
- [x] XFER2 (L) **Export**: admin endpoint + background job
  producing the bundle; optional artwork inclusion (files
  under `artwork/` in the zip, off by default with a size
  warning); download from the Jobs UI.
  *Done 2026-11-24, per D14/D25, format v1 as it stands (no
  audio tables — the §9 proposal is still open):*
  `crates/server/src/export/`. `POST /api/v1/admin/export`
  (`include_hashes` = the explicit confirm, `include_artwork`;
  both off by default) queues an `export_bundle` job. The job
  reads everything in one `REPEATABLE READ` snapshot, writes in
  the spec's fixed order, and keeps the zip in
  `<cache>/exports/`. There is also an estimate route for the
  size warning, plus download and delete routes. Jobs page:
  "Export the server" (artwork opt-in with its size, no hash
  option — XFER8's page owns that warning), and Download / Delete
  on the finished row. Exports land in the Activity feed. Four
  readings for veto are in `docs/IMPORT-EXPORT.md` §11; the first
  is that a stale duplicate image row is dropped rather than
  failing the export.
- [x] XFER3 (L) **Import**: upload → parse → **dry-run
  report** (creates / updates / conflicts, matched by
  username, library name, item stable_key/provider ids) →
  apply as a job. Idempotent; import never deletes anything
  by default; conflicting usernames are reported, not merged.
  *Done 2026-11-25, per D14/D25/D37/D38, format v1 as it
  stands (no audio tables — the §9 proposal is still open):*
  `crates/server/src/import/`. `POST /api/v1/admin/import`
  streams the zip to `<cache>/imports/` (4 GiB cap; each
  document 512 MiB unpacked, now checked by `BundleReader`),
  opens it with `BundleReader` and answers with a dry-run
  report; `…/{id}/dry-run` re-runs it with the admin's
  replacement library folders; `…/{id}/apply` queues an
  `import_bundle` job (own worker, like the export's);
  `DELETE …/{id}` drops an upload. Dry run and apply are one
  walk in one transaction (rolled back / committed), in the
  spec's insert order, so the report is what the apply does.
  Never deletes; rows with a clock change only when the
  bundle's copy is newer, rows without one are only added;
  re-import changes nothing, Activity included. Users match by
  username + `created_at` (same account) or conflict, except
  D38: a pristine bootstrap admin is adopted by the bundle's
  admin. D37: hash-less users (and PIN'd profiles) are created
  with a locked hash; new `PUT /api/v1/admin/users/{id}/password`
  plus "Set password" / "No password" on Server → Users. Items
  match on key, then a unique provider id; new items arrive
  unavailable until a scan. Artwork is extracted only by the
  reader's names, hash-checked, into the artwork cache. Eleven
  readings for veto are in `docs/IMPORT-EXPORT.md` §12.
- [x] XFER4 (L) **Sidecar metadata with the media files**:
  per-file `<name>.parlour.json` (series: folder-level
  `series.parlour.json` + per-episode files), versioned,
  holding item metadata (titles, year, provider ids, genres,
  overview, rating, cast, segments). Scanner reads sidecars
  **before** provider lookup and treats them as
  authoritative for those fields; a metadata job rewrites
  sidecars when matched metadata changes. Atomic writes
  (temp + rename).
  *Done 2026-11-25, per D14 (audio proposal §9 / D36 still open —
  sidecars carry no per-user state either way):* spec
  `docs/IMPORT-EXPORT.md` §13, format `parlour-sidecar` v1 (strict:
  version first, unknown fields are errors; present = authoritative,
  absent = from the provider). Code `crates/catalog/src/sidecar/`.
  `<video stem>.parlour.json` per movie/episode file,
  `series.parlour.json` in the series folder. The scan applies new
  or changed sidecars (fingerprinted in the new `item_sidecars`) and
  re-applies them when a video is re-read; the matcher's new rule 0
  fetches the sidecar's provider id, and every automatic match puts
  the sidecar's fields back over the provider's. An admin's
  fix-match wins over the sidecar (rewrites it, or marks it
  overridden until the file changes). The `fetch_metadata` job (and
  manual apply) rewrites matched items' sidecars only where
  `libraries.write_sidecars` is on — a new column, **default off,
  with no API or UI yet** (XFER5 turns it on); byte-identical files
  are left alone, writes are temp + rename. Segments: manual rows
  only, tied to the video's byte size. Neither the column nor
  `item_sidecars` is in the bundle (format v1 unchanged). Twelve
  readings for veto are in §13.9.
- [x] XFER5 (M) **Sidecar write opt-in**: per-library
  `write_sidecars` flag (default off — media mounts are
  read-only today); when on, XFER4 writes + optionally
  copies poster/backdrop as `poster.jpg` / `backdrop.jpg`
  next to the media. The flag + mount change is an explicit
  ops step, documented in the task PR.
  *Done 2026-11-26, per D14 (audio proposal §9 / D36 still open —
  untouched):* spec `docs/IMPORT-EXPORT.md` §13.10–§13.12. The flag
  changes only through `PUT /api/v1/admin/libraries/{id}/write-sidecars`
  (admins; `movies` / `shows` libraries; logged in Activity under
  "Library settings"). Creating or editing a library with the field
  is refused, and an import never sets it. The admin library view
  reports each root folder's writability (`access(2)`, nothing
  written). **Server → Library** has a per-library card with the
  state, the folders, and a confirmed "Let Parlour write here…", plus
  a library-wide **Download artwork** action (new
  `POST …/libraries/{id}/artwork`). Nothing is written until the flag
  is on **and** the folder is mounted writable. The mount step (a
  writable bind mount for just that library's folder, the container
  user, recreate) is in §13.11. A read-only mount fails cleanly: the
  job lists each path and still succeeds, and a warning notice stays
  up until the folder can be written or the flag is off. The artwork
  step (`download_item_artwork`) copies a matched movie's or series'
  cached JPEG poster and backdrop as `poster.jpg` / `backdrop.jpg`
  into folders that belong to that item alone (never a library root
  or a shared folder). Writes are atomic, identical files are left
  alone, and a file Parlour didn't write is never replaced (new
  `sidecar_artwork` table, LeftOut of the bundle). Parlour's own
  copies refresh when the cache changes and are never deleted. Ten
  readings for veto are in §13.12.
- [x] XFER6 (S) **NFO interop**: scanner also reads
  Kodi/Emby-style `.nfo` (ids + title) as an input source;
  XFER4 can optionally write `.nfo` alongside the JSON.
  *Done 2026-11-25, per D14 (audio proposal §9 / D36 still open —
  untouched; an NFO holds no per-user state):* spec
  `docs/IMPORT-EXPORT.md` §13.13–§13.14. Code
  `crates/catalog/src/sidecar/nfo.rs` (streaming `quick-xml` reader,
  deterministic writer) and `nfo_sync.rs`. **Read:** `<stem>.nfo`
  beside each movie/episode video, `movie.nfo` only in a folder that
  belongs to one movie, `tvshow.nfo` in each series folder;
  `season.nfo` ignored. Only the root's direct `<title>` and ids
  (`<uniqueid type=tmdb|tvdb|imdb>`, `<tmdbid>`, `<tvdbid>`,
  `<imdbid>`) are read; `<season>` / `<episode>` are checks;
  year, plot and the rest are deliberately not read. The scanner's
  NFO pass runs after the sidecar pass (fingerprinted in the new
  `item_nfos`, `nfos_applied` in the scan report). A bad NFO is listed
  on the scan job and the scan carries on. **Precedence:** fix-match >
  sidecar > provider > NFO > file name; the matcher's new rule 0b
  fetches the NFO's id (after the sidecar's rule 0, before the file
  name's rule 1). The sidecar beats the NFO field by field without a
  report, and a fix-match overrides the NFO until its file changes.
  **Write:** under the same `write_sidecars` opt-in (no switch of its
  own), same scope, atomic, identical bytes left alone. The written
  NFO holds only title, year (or season / episode) and ids. Each
  write is recorded by SHA-256 in the new `sidecar_nfos`, so an NFO
  another program wrote is never replaced (listed as
  `nfos_left_alone`). Parlour's own NFO isn't re-read as new input.
  Both tables are LeftOut of the bundle (format v1 unchanged).
  Eleven readings for veto are in §13.14.
- [x] XFER7 (M) **Automatic backups**: nightly export job to
  a configurable folder with retention (ties into the
  Cross-cutting backups item); restore = XFER3.
  *Done 2026-11-25, per D14/D25, format v1 as it stands (no audio
  tables — the §9 proposal / D36 is still open):* spec
  `docs/IMPORT-EXPORT.md` §15; code `crates/server/src/backup.rs`
  and `run_backup_job` in `export/mod.rs`. The existing nightly tick
  (after 07:30 UTC) queues one `export_bundle` job a day with
  `trigger: nightly`; the export worker runs the same export as a
  manual one into `PARLOUR_BACKUP_DIR` (absolute; **unset = no
  backups**) as `parlour-backup-YYYYMMDD-HHMMSS.zip` (UTC), written
  as `.part` and renamed. Then retention keeps the newest
  `PARLOUR_BACKUP_KEEP` (1–365, default 7) by name, deleting only
  files named exactly like a nightly bundle (and stale `.part`s),
  only after a successful write. A missing folder (never created:
  an unmounted disk), a non-folder or an unwritable one fails the
  job with the path; the next night retries (one try per UTC day).
  Surfaced on the Jobs page ("Nightly backup": Download, no Delete,
  "Removed by retention"), as a "Nightly backup failed" Dashboard
  notice, in the Activity feed, and the folder joins the D16
  free-space check. Server → General shows the setting. **No hashes
  and no artwork** (D14's confirm is per export): a restored user is
  locked until an admin sets a password (D37). **Not a complete
  host-move story on its own:** no logins, no audiobook progress
  (D36) — the Postgres dump in the Cross-cutting backups item covers
  those and stays production work. Seven readings for veto are in
  §15.
- [x] XFER8 (M) **Admin UI**: Server → Import/Export page —
  export (options + download), import (upload, dry-run
  report render, apply), per-library sidecar status.
  *Done 2026-11-25, per D14/D25/D37/D38 and the owner's new **D39**
  (backups are set up in the web UI), format v1 as it stands (no audio
  tables — the §9 proposal / D36 is still open):* spec
  `docs/IMPORT-EXPORT.md` §16. `/admin/import-export` has four parts.
  **Export:** artwork (with its size estimate) and password/PIN hashes
  behind the §6 warning plus a confirm; the server's bundles with
  Download / Delete. **Import:** upload → the dry run rendered from
  XFER3's report (`web/src/lib/ImportReport.svelte`), with D38's
  take-over and D37's no-password line in a "Before you apply" box,
  accounts, libraries (with replacement folders and "Check again"),
  every tally, conflicts and notes → Apply (confirmed) → the job's
  report under Recent imports; waiting uploads are listed (new
  `GET /api/v1/admin/import`). **Nightly backups (D39):** folder, keep
  and hashes, stored in the new `backup_settings` table
  (`GET`/`PUT`/`DELETE /api/v1/admin/backup`); the env vars are the
  bootstrap default until a save; a saved blank folder is off; read
  fresh, no restart; hashes off by default and only with the warning;
  every change audited. Nothing is enabled on any host. **Sidecar
  status:** new `GET /api/v1/admin/sidecars` per library — XFER5's
  opt-in, folder writability and notice, and the counts the ledgers
  already keep; the switch stays on Server → Library. Jobs page: the
  export form moved here (finished rows keep Download / Delete);
  General shows backups read-only and links here. New `kind` filter on
  `GET /api/v1/admin/jobs`. Twelve readings for veto are in §16.7.
  **Phase 8 "Done when": passed end to end for the bundle half** —
  `tests/import_export_page_flow.rs` exports a seeded server from the
  page's endpoints, imports it into a freshly created database through
  upload → dry run → apply, and the new server exports the same users,
  profiles and watch history (old passwords work). The sidecar half
  (copying a movie folder carries its metadata) was shown by XFER4's
  `sidecar_flow` and still passes; both on a throwaway Postgres, not
  the live instance or a real host move.
- **Done when:** the whole server state survives a host
  move — bundle out on the source host, bundle in on a fresh install,
  same users/profiles/watch history — and copying a movie
  folder to a new drive carries its Parlour metadata with it.

## Phase 9 — Segments: intro/credits detection, skip, autoplay next (`catalog`, `playback`, `web`, D15)

- [x] SEG1 (M) **`media_segments`**: migration + types —
  (item_id, kind intro/credits/recap, start_ms, end_ms,
  source chapters/fingerprint/manual, confidence);
  playback-info returns the file's segments; manual source
  always wins over auto.
  *Done 2026-11-15:* one row per (item, kind, source) so a
  detector re-run never touches a manual row; playback-info
  `segments` = at most one per kind, manual first, else
  highest confidence (tie → chapters before fingerprint).
- [x] SEG2 (M) **Cheap detection pass**: `DetectSegments`
  job — ffprobe chapters named intro/opening/credits, plus
  black-frame + silence heuristics at head/tail. Runs on
  scan for series episodes; fills SEG1 with source=chapters
  or a low-confidence heuristic row.
  *Done 2026-11-15:* a scan queues `detect_segments` when an
  episode's playback file is new or changed (per-file
  `segments_detected_at`, cleared by the scanner); own
  worker. Chapters at 1.0; otherwise black + silence per
  D17/D18, stored as source `heuristic` at 0.5; tie-breaks
  per D19. The 0.6 floor in `effective_segments` keeps
  every guess away from the player; manual rows are exempt.
- [x] SEG3 (L) **Audio-fingerprint detection**: fingerprint
  each episode's audio (ffmpeg chromaprint) once, cache by
  file hash; cross-correlate episodes within a season —
  the long common segment inside the first ~25% is the
  intro; a common tail segment is the credits. Confidence
  from match length/quality; below threshold → no segment,
  never a guess. This is the Jellyfin intro-skipper method;
  implement from the algorithm description, no borrowed code.
  *Done 2026-11-15, per D20* (confidence = quality ×
  agreement; length is a gate): `parlour_catalog::fingerprint`,
  run by `detect_segments` after SEG2's pass, season by
  season. Head (first 25 %, ≤ 10 min) and tail (last 600 s)
  prints cached in `audio_fingerprints` by SHA-256 of size +
  first/last 4 MiB; every pair of a season's episodes tried
  at every alignment; each episode keeps what most of the
  season shares, median edges; stored as source
  `fingerprint` ≥ 0.6 only where chapters left the kind
  open. Migration resets `segments_detected_at` once so
  existing seasons get matched. Evidence is synthetic
  only — no real episodes on oryx yet.
- [x] SEG4 (M) **Segment editor**: on the item admin view —
  list segments, add/edit times/delete, "preview from here"
  seek in the player; saves as source=manual.
  *Done 2026-11-19, per D21:* an admin-only Segments section
  on `/item/[id]` for anything with a playable file, movies
  included, backed by `/api/v1/admin/items/{id}/segments`.
  Lists every stored row with what it means for playback;
  the admin's times save as the kind's `manual` row (1.0),
  checked only for 0 ≤ start < end ≤ the file's length.
  Deleting a detected row stores a manual "no segment of
  this kind here" marker (a manual row with no times,
  migration `20261119000000`) that `effective_segments`
  honours over every detector and every re-run; deleting a
  manual row — times or marker — hands the kind back to
  detection. "Preview" opens `/watch/[id]?preview=<ms>`:
  the player starts there and sends no playback reports.
- [x] SEG5 (M) **Skip in the player**: Skip Intro / Skip
  Credits button while the playhead is inside a segment
  (web first); per-profile mode in Preferences → Playback
  (UI7): button / auto-skip / off.
  *Done 2026-11-19, per D22:* playback-info carries the
  active profile's `segment_skip`, read fresh every time.
  The web player (`lib/skip.ts`) offers Skip Recap / Intro /
  Credits while the playhead is inside one; in auto mode it
  skips each segment once — the first time playback reaches
  it, starting inside it included — says "Skipped the
  intro", and offers the button on the way back in. A skip
  lands on the segment's end; one ending within 1 s of the
  file's end ends playback there, with the usual stopped
  report (so the item counts as played). A preview never
  skips by itself and always offers the button. F and a new
  button put the whole player area in full screen;
  Chromium's own full-screen button is hidden (in Chrome
  151 `controlslist` alone only greys it out), while Firefox
  and Safari keep theirs.
- [x] SEG6 (M) **Autoplay next episode**: playback-info
  gains `next_episode` (reuse the 1.6 next-up query);
  at credits-start or file end, a countdown card (10 s,
  poster + title, Play now / Cancel); on fire: stopped
  report for the old episode + start for the new one, so
  Continue Watching and affinity data stay correct.
  Per-profile toggle (default on), Preferences → Playback.
  *Done 2026-11-19, per D23:* playback-info carries
  `next_episode` — the next episode in series order
  (season, then episode, into later seasons), played or
  not, skipping any with no available file; not the
  next-up query, whose unplayed-only filter would stop a
  rewatch — shaped like a Next Up row, plus the profile's
  `autoplay_next`, read fresh every time. The web player
  (`lib/autoplay.ts`, `lib/NextEpisodeCard.svelte`) puts
  the card up when the credits begin, or at the end of
  the file, and counts 10 s while the video plays or has
  ended, waiting while it is paused; the card stands in
  for Skip Credits and the automatic skip. Play now, or
  the count running out, rolls into the next episode in
  the same player, so full screen stays and the URL is
  replaced without a new history entry: the old
  episode's stopped report (at the end of the file when
  the credits run there, so it counts as played; else at
  the playhead), then the next one's start report from
  its resume point — a played one from 0 — with no
  resume prompt. Cancel ends autoplay for that viewing
  and gives the credits the Skip button whatever the
  mode. A preview gets no card.
- [x] SEG7 (S) **Still-watching prompt** (stretch): after
  3 episodes autoplayed back-to-back, the countdown card
  asks once; resets on any interaction.
  *Done 2026-11-20, per D24:* the web player counts the
  rolls its countdown fired (`lib/stillWatching.ts`). After
  three in a row with no interaction — the episode the
  viewer started plus three autoplayed ones — the card at
  the end of the fourth asks "Still watching?" instead of
  counting down: Keep watching plays the next episode now,
  Stop does what Cancel does. It waits as long as it takes
  while the episode plays out to its end and the usual
  stopped report, and nothing else plays. Any key press,
  click, tap or wheel turn on the page, or a play, pause,
  seek or volume change the player didn't make itself,
  starts the count over and turns an asking card back into
  the 10 s countdown. Play now, Keep watching and Stop count
  as interactions too, so their rolls don't count. The
  player's own actions — the roll's pause and play, the
  automatic skips, the resume seek and hls.js's own seeks —
  don't count, and neither does moving the pointer. The
  count lives only in the open player page: a roll keeps
  it, while a reload or another item starts it over.
  Nothing is stored on the server, there is no new
  preference, and a preview never asks.
- **Done when:** a season with a shared intro gets Skip
  Intro on every episode with no manual work, episodes roll
  into each other hands-free, and turning it off per profile
  actually turns all of it off.

---

## Phase 10 — Native audiobooks (`catalog`, `server`, `web`, D26–D30 decided 2026-11-24)

Spec: `docs/AUDIOBOOKS-PODCASTS.md`. Audiobooks become a
first-class library in the shared catalog (ARCHITECTURE §7/§10),
not an Audiobookshelf-compat story. AB1–AB5 are the first PR;
the rest wait on the owner's decisions.

- [x] AB1 (M) **Schema**: item kind `audiobook`;
  `media_files.track_index`; `book_chapters` (book-global
  times); `book_progress` per profile + book (position,
  duration, finished, finished_at, last_listened_at). The
  progress table and scope are provisional until **D29**.
  *Done 2026-11-23:* migration `20261123000000_audiobooks.sql`.
- [x] AB2 (M) **Scanner for audiobooks libraries**: audio
  allowlist; one book per folder holding audio, disc folders
  (`CD 1`, `Disc 2`, `Part 3`; *AB11: not `Part`*) folded into their parent, loose
  root files one book each; track order disc tag → disc folder → track tag →
  natural file name; ffprobe tags → title / authors /
  narrators / year / overview / genres; chapters from the files
  or one per track; `cover.jpg`/`folder.jpg` as the poster.
  Idempotent, missing-marking as for video (C8).
  *Done 2026-11-23:* `parlour_catalog::audiobooks`; `scan_library`
  hands audiobooks libraries to it. A book with any new, changed or
  missing file is re-probed and rebuilt whole; unchanged books are
  skipped unprobed. Covers are `images` rows (variant `file`)
  pointing into the media folder, served by the existing artwork
  endpoint.
- [x] AB3 (M) **Native API**: `GET /api/v1/audiobooks` (list,
  progress inline), `GET /api/v1/audiobooks/{id}` (tracks with
  offsets + tokenised stream URLs, chapters),
  `GET …/tracks/{index}/stream` with HTTP Range.
  *Done 2026-11-23:* `crates/server/src/audiobooks.rs`. Stream URLs
  reuse `/api/v1/stream/{file_id}` with its 6 h HMAC token.
- [x] AB4 (S) **Progress API**: `GET|PUT|DELETE
  /api/v1/audiobooks/{id}/progress`, bulk
  `GET /api/v1/audiobooks/progress?since=`. Book-global
  position, clamped to the book's length; finished only when
  a client says so; last write wins (D29, D33 open).
  *Done 2026-11-23:* per profile, own table, explicit finished, last
  write wins. All four are provisional until D29/D33.
  *D29/D33 decided 2026-11-24 (mirror ABS): per profile and
  own table stay; auto-finish, the hide flag and client
  timestamps are AB11.*
- [x] AB5 (M) **Minimal web**: an audiobooks library lists
  books; `/book/[id]` plays track after track in `<audio>`, with
  chapters, resume, and progress writes; `audiobook` items
  elsewhere link there.
  *Done 2026-11-23:* `web/src/lib/BookShelf.svelte`,
  `web/src/routes/book/[id]`. Checked in headless Chromium against
  a private instance.
- [x] AB6 (M) **Metadata providers + embedded covers** —
  after **D30**. *D30 (2026-11-24): mirror ABS — per-library
  precedence list, manual match (Google Books, Open Library;
  Audnexus after a terms check), embedded covers when no image
  file.*
  *Done 2026-11-26:* `libraries.metadata_precedence` (default
  folder → tags → nfo → txt → opf → abs_json → sidecar, later
  wins; edited per library on Server → Library); tags from the
  first track only; folder authors split ABS's way; readers for
  ABS-style `.nfo`, `desc.txt` / `reader.txt`, `.opf`, ABS's
  `metadata.json` and `book.parlour.json` (`book_meta.rs`).
  Manual match per book (`/book/[id]`, admin; Google Books or
  Open Library; the admin picks overwrite or fill gaps) and a
  library-wide quick match (Google Books, fills gaps only, ABS's
  confirmed default). The Google key is optional and travels
  only in a header. Audnexus is left out: no published terms
  permit it. Embedded covers go into the artwork cache when the
  folder has no image. A match is kept server-side
  (`book_sidecars`) and written beside the book only under
  `write_sidecars` (XFER5). Spec: AUDIOBOOKS-PODCASTS.md
  "Metadata sources, matching and covers (AB6)" (12 readings for
  veto); IMPORT-EXPORT.md §13.15. **D40** (does a match travel in
  the bundle?) and D36 are open. *D40 decided 2026-12-02, option (b):
  the match and the precedence travel in format v2 (review/fix loop);
  D36 is still open.*
- [x] AB7 (M) **Series + author browsing** — after **D28**.
  *D28 (2026-11-24): mirror ABS — `series` records + a book ↔
  series join with a sequence; series from the
  `Author/Series/Title` folder.*
  *Done 2026-11-26:* `series` (one per library + name, case-blind)
  and `book_series` (sequence on the link; a book can sit in several
  series), migration `20261130000000_series.sql`. A book's series
  are part of AB6's merge: the `folder` source gives the series
  folder (no sequence until AB11's title-folder parsing), the `tags`
  source ABS's series tags (`series`/`series-part` and their
  fallbacks, `grouping` as `Name #n; …`); a later source replaces
  the list whole; links are rebuilt with the book and empty series
  removed after each scan, so re-scans duplicate nothing. Authors
  are the existing `item_people` rows (no migration). API
  `GET /api/v1/series[/{id}]`, `GET /api/v1/authors[/{id}]`; books
  gain `series` + `author_refs`. Web: Books / Series / Authors views
  on an audiobooks library, `/series/[id]` (sequence order),
  `/author/[id]`, linked from `/book/[id]`. Follow-up item 7
  decided: narrators stay `people` rows. Both new tables stay out of
  the bundle (rebuilt by a scan; format v1 unchanged). Spec:
  AUDIOBOOKS-PODCASTS.md "Series and authors (AB7)" (12 readings for
  veto). D36 and D40 are still open. *(D40 decided 2026-12-02: format
  v2, review/fix loop. D36 is still open.)*
- [x] AB11 (M) **Align AB1/AB2/AB4 with ABS** (D28/D29): the
  numbered "Follow-up from D28–D35" list in
  `docs/AUDIOBOOKS-PODCASTS.md` — disc folders without `Part`,
  title-folder parsing, nearest-folder author, author
  splitting (folder names done in AB6), auto-finish under 10 s
  remaining, the
  hide-from-Continue flag, client timestamps.
  *Done 2026-11-26 (follow-up items 1, 3, 4, 8, 9, 10; item 5 needed
  nothing more):* disc folders are only `CD` / `Disc` / `Disk` +
  optional whitespace + 1–3 digits, so `Part 1` (and `Disc-1`) is a
  book of its own — its identity moves; the library on oryx holds no
  audiobooks, so the owner's real library wasn't checked. The `folder`
  source parses the title folder (ASIN `[…]`, narrator `{…}`, the
  series sequence when there is a series folder, a leading year, and a
  subtitle behind a per-library "parse subtitles" setting, off) and
  takes the nearest author folder; a folder series now has its
  sequence. Merge rules `ab11.1` (one re-merge). Per-library
  `finish_remaining_seconds` (10) / `finish_percent` (off) on
  `GET|PUT /api/v1/admin/libraries/{id}/audiobook-settings`, edited on
  Server → Library. Progress writes follow ABS: auto-finish at the
  threshold, a finished book moved back is unfinished, un-finishing by
  hand resets to 0, `hidden` cleared by the next move, the client's
  `client_updated_at` stored (last arrival still wins; `updated_at`
  stays the sync cursor). Migration
  `20261201000000_ab11_align_abs.sql`; the new columns stay out of the
  bundle (`book_progress` stays D36's open proposal). Spec:
  AUDIOBOOKS-PODCASTS.md "Aligning with Audiobookshelf (AB11)" (12
  readings for veto).
- [x] AB8 (S) **Listening in Now Playing / Activity, Home
  "Continue listening"** — after **D29** / **D35**. *D29
  (2026-11-24): ABS's shelves (Continue Listening with a
  per-item hide, Continue Series, Listen Again, …); listens are
  sessions, no `play_count` bump.*
  *Done 2026-11-26 (follow-up item 13):* a listen is a session in the
  new `listening_sessions` (per profile; migration
  `20261202000000_ab8_listening_sessions.sql`). The web player opens,
  beats and closes it through the existing
  `POST /api/v1/playback/{start,progress,stopped}`, which branch on an
  audiobook: no `user_data` row, no `play_count`; listening time is the
  player's measure capped by the clock; a new start on the same book
  replaces an open session, an hour's silence closes one (15-minute
  tick), and a report on a closed one opens a fresh one. Open sessions
  sit in the live registry, so **Now Playing** shows them and its Stop
  works (every track's token revoked); closed ones write a
  `playback.listened` **Activity** line. Per-profile
  `GET /api/v1/listening/sessions` and `…/stats?tz=` (Preferences →
  Listening), admin `GET /api/v1/admin/listening/sessions` (under Now
  Playing on Server → Sessions). `GET /api/v1/audiobooks/home` gives
  ABS's seven shelves (Continue Listening, Continue Series, Recently
  Added, Recent Series, Discover, Listen Again, Newest Authors, as ABS's
  queries have them); they are Home Screen rails on Home (Continue
  Listening can't be hidden) and the shelves of an audiobooks library's
  new default **Home** view. A Continue Listening card has the hide
  control and Mark as finished; a hidden book's page offers "Show it
  there again". `listening_sessions` is *Proposed* in the bundle (D36
  still open; format v1 unchanged). Spec: AUDIOBOOKS-PODCASTS.md
  "Listening sessions and Home shelves (AB8)" (13 readings for veto).
- [ ] AB9 (M) **CANCELLED 2026-11-24 by D27 — not to be
  built.** Original: importer from the owner's Audiobookshelf
  (progress + finished) — only if **D27** says yes.
- [x] AB10 (S) **Transcode fallback** for book codecs a
  client profile can't play (AAC), using CL5's profiles.
  *Done 2026-11-26:* audio profiles in `parlour_playback`
  (`AudioProfile`, `decide_audio`): `web` (browsers: MP3, AAC in MP4,
  16/8-bit WAV), `android` for phones and Fire TV (ExoPlayer's platform
  decoders: adds FLAC and Ogg Opus/Vorbis/FLAC) and `ios`/`tvos`
  (AVPlayer: adds ALAC and FLAC), as container + codec pairs, named by
  the client, never sniffed. `GET /api/v1/audiobooks/{id}?client=`
  gives each track a `plan`, and a track the profile can't play gets
  `GET /api/v1/stream/{file}/aac.m4a`: AAC in MP4 (ADTS AAC copied,
  everything else converted), made once per track by the runner the
  video remux now shares, kept and stamped with its source, index first
  so Range seeks it, 503 + `Retry-After` until ready, same stream token
  (an admin stop revokes it). Without `client` the answer is AB3's. The
  book detail starts the resume track's copy; the web book page names
  `web`, waits for a copy with a visible note (seeks kept), asks for the
  next track's ahead, and says why a track is converted; Now Playing
  shows a book's plan. Sessions, progress writes, auto-finish, the hide
  flag and the shelves are unchanged. No migration; bundle untouched.
  First play of a converted track waits ~40 s per hour of audio (oryx,
  ffmpeg 5.1). Spec: AUDIOBOOKS-PODCASTS.md "Transcode fallback and
  audio profiles (AB10)" (13 readings for veto).
- **Done when:** the owner's real audiobook folders scan into
  Parlour with sensible titles, authors and chapters; a book
  plays in the web UI; and a position written by one client is
  where another client resumes.

## Phase 11 — Podcasts (`integrations`/`catalog`, `jobs`, `server`, `web`; D31–D32 decided 2026-11-24)

**2026-11-24:** D31/D32 mirror Audiobookshelf's podcast model —
podcasts are a library reached by the normal access grants (no
per-profile subscriptions), admin-only adding, server downloads
episodes (an undownloaded one streams by redirect to its enclosure —
D32 as amended 2026-11-27), per-show auto-download (off) /
hourly check / keep N (0 = all) / 3 new per check. Details:
`docs/AUDIOBOOKS-PODCASTS.md` → Phase 11. The lines below keep
their original wording; read them through that.

POD1 (the schema), POD2 (feed checks), POD3 (downloads and
retention), POD4 (managing feeds), POD5 (the listener API), POD6
(the web pages and player), POD7 (directory search) and POD8
(playlists, collections and bookmarks) are built. Spec:
`docs/AUDIOBOOKS-PODCASTS.md`.

- [x] POD1 (M) **Schema**: `podcasts` (feed URL, metadata,
  ETag/Last-Modified, refresh state), `podcast_episodes`
  (guid, enclosure, published, duration, local file),
  subscriptions shaped by **D31**, episode progress in the
  same shape as `book_progress`.
  *Done 2026-11-26:* migration `20261203000000_pod1_podcasts.sql`.
  `podcasts` is one row per feed in a podcasts library. It holds:
  - the feed URL, unique per library;
  - the show as the feed describes it, plus a cached artwork path;
  - `folder_path`, the show's folder inside the library's writable
    store (D32; no store created, no mount changed);
  - the ETag / Last-Modified validators;
  - the refresh state (last checked, last error, failures in a row);
  - D32's per-show settings as columns, with ABS's defaults:
    auto-download off, `0 * * * *`, keep 0 = all, 3 new per check.

  As in ABS, the schedule runs only while auto-download is on, and
  that flag is what the 24-failure rule turns off.
  `podcast_episodes` is one row per feed item with an enclosure. It
  holds:
  - the guid, unique per show, with the enclosure URL standing in when
    there is none;
  - the enclosure (URL, type, length), published time and the feed's
    duration;
  - season, episode and type, and the Podcasting 2.0 chapter and
    transcript links;
  - the local copy's path, size, probed length, container and codec,
    all NULL until POD3 downloads it.

  D31: there is no subscriptions table. A profile reaches shows only
  through its `library_access` grant on the podcasts library. D29:
  episode progress shares `book_progress`:
  - a nullable `episode_id` beside `item_id`, exactly one set;
  - each unique per profile (the primary key became `UNIQUE
    (profile_id, item_id)`, so book queries are unchanged);
  - AB11's write rules apply as they are.

  There is no API and no UI (POD5/POD6). Both new tables are left out
  of the bundle, which stays at format v1. Episode progress follows
  `book_progress`'s open proposal (D36). Flow:
  `podcast_schema_flow.rs`. Spec: AUDIOBOOKS-PODCASTS.md "Schema
  (POD1)" (12 readings for veto).
- [x] POD2 (M) **Feed fetch + parse**: RSS 2.0 + iTunes
  namespace (+ Podcasting 2.0 chapter/transcript links), a pure
  fixture-tested parser, conditional GET, a `refresh_podcasts`
  job on the Postgres queue at **D32**'s cadence, and a
  Dashboard notice for feeds failing repeatedly.
  *Done 2026-11-26:* no migration (every column is POD1's).
  - **Parser.** `parlour_catalog::podcast_feed` is pure and
    fixture-tested: an episodic feed, a serial feed, odd items and
    an HTML page, in `crates/catalog/tests/fixtures/podcasts/`.
  - **Check.** `parlour_catalog::podcasts` does the conditional GET
    (ETag / Last-Modified; a 304 only stamps the check), stores the
    show and a row per feed episode (matched by guid, then enclosure
    URL; nothing downloaded), and counts failures. The 24th failure
    in a row turns `auto_download` off; a success clears the count.
  - **Schedule.** A once-a-minute tick queues one `refresh_podcasts`
    job when a show with `auto_download` on is due at its five-field
    cron schedule (`parlour_jobs::cron`, UTC). The job has its own
    worker, and a job naming one show (`podcast_id`) checks it
    whatever its schedule says.
  - **Notice.** A Dashboard notice per show from the 3rd failure in
    a row, with the count; an error from the 24th; cleared after a
    success.

  No API, no UI, no download. The bundle is unchanged (format v1,
  D36 open). Flow: `podcast_refresh_flow.rs`. Spec:
  AUDIOBOOKS-PODCASTS.md "Feed fetch and parse (POD2)" (13 readings
  for veto).
- [x] POD3 (M) **Episode download + retention** per **D32**,
  into a writable podcast store (never a media mount).
  *Done 2026-11-26:* no migration (every column is POD1's).
  - **Store.** The podcasts library's folder is the store; Parlour
    never creates it. A store overlapping another library's folder is
    refused. A show's folder is named from its title the first time
    something is downloaded into it, unique in the store. On oryx the
    store is a `parlour-podcasts` volume at `/podcasts` in
    `docker-compose.yml`. Sullivan's disk is still to be decided
    (D32), before POD3 runs in production.
  - **Download.** It rides on the `refresh_podcasts` run, after a
    successful check of a show with `auto_download` on. New episodes
    are as in ABS (published after the newest download, else the
    previous check), newest first, at most
    `max_new_episodes_per_check`. Each goes to a temporary file, is
    probed with ffprobe (`probe_audio`) and is renamed into place;
    only then are the `file_*` columns and `downloaded_at` filled.
    A failure leaves the row undownloaded and no file, and is listed
    on the job by show and episode title, never by URL.
  - **By hand.** A job `{"episode_id": …}` downloads one episode
    whatever the show's settings (POD4's hook).
  - **Retention.** The oldest dated download over
    `max_episodes_to_keep` loses its file, one per check. The row
    stays, "not downloaded", with its progress (reading 1).
  - **Scans.** Podcasts libraries are never scanned, so the store's
    files aren't catalogued as videos.

  No API, no UI. The job is now labelled "Podcast check and download".
  The bundle is unchanged (format v1, D36 open). Flow:
  `podcast_download_flow.rs`. Spec: AUDIOBOOKS-PODCASTS.md "Episode
  download and retention (POD3)" (12 readings for veto).
- [x] POD4 (M) **Manage feeds in the UI**: add by URL, OPML
  import/export, refresh now, per-feed settings; who may add
  is **D31**.
  *Done 2026-11-26:* no migration (every column is POD1's).
  - **Who.** Admins only (D31): every route is under
    `/api/v1/admin/` and is a 404 for anyone else. There are no
    subscriptions.
  - **Add by URL.** The feed is fetched and read in the request. An
    address that isn't an http(s) feed is refused with a plain error
    that never repeats the address (a paid feed's token), and nothing
    is stored. A duplicate in the library is a 409. A feed that reads
    is stored together with its first check, so the show is never
    empty. Nothing is downloaded, and the folder is still named at the
    first download (POD3).
  - **OPML.** Import adds each feed the same way, four at a time. It
    skips feeds already in the library and repeats in the file, and
    reports added / skipped / not added by name, never by address.
    Export downloads the library's shows as OPML 2.0, which imports
    back (round trip).
  - **Refresh now / Download.** They queue POD2's `{"podcast_id"}`
    and POD3's `{"episode_id"}` jobs, and a second click returns the
    waiting job. An episode that already has a file is a 409.
  - **Settings.** D32's four settings, with an unreadable or
    never-firing cron schedule refused at input (POD2 reading 4).
  - **Pages.** Server → Podcasts lists a library's shows, with the add
    form, OPML import and export. A show's page has its check state,
    settings, details and episode list with "Download". The
    Dashboard's failing-feed notice links to the show's page.

  Not here: playback, the listener pages and API (POD5/POD6), removing
  a show, and the podcasts library's finish rule (POD5). The bundle is
  unchanged (format v1, D36 open). Flow: `podcast_manage_flow.rs`.
  Spec: AUDIOBOOKS-PODCASTS.md "Managing feeds (POD4)" (13 readings
  for veto).
- [x] POD5 (M) **Native API**: podcasts, episodes, episode
  stream (Range; or redirect to the enclosure if not
  downloaded), progress get/put/delete, OPML.
  *Done 2026-11-27:* built to **D41** (decided 2026-11-27: a
  per-profile explicit flag, on by default) and **D32 as amended**
  (2026-11-27: an undownloaded episode streams by redirect).
  Migration `20261204000000_pod5_explicit_episode_sessions.sql`.
  - **Routes.** `GET /api/v1/podcasts` (the reachable shows, with
    counts and this profile's finished / in-progress) and
    `/api/v1/podcasts/{id}` (the episode list, serial oldest first,
    episodic newest first). `GET /api/v1/podcast-episodes/{id}`, its
    `/stream`, `/aac.m4a` and `GET|PUT|DELETE …/progress`.
  - **Who.** A profile reaches shows only through its grant on the
    podcasts library (D31). With its `allow_explicit` off (D41), an
    explicit show and everything of it is a 404. The grant and the
    flag are re-checked on every stream request, token or not.
  - **Stream.** A downloaded episode streams with Range, and AB10's
    plan and AAC fallback are widened to it. An undownloaded one is a
    `302` to its enclosure (`no-store`, `no-referrer`). That is the
    only place the enclosure address leaves the server, never in an
    answer, error, log, job, notice or Activity line.
  - **Progress.** AB11's `apply_write`, unchanged, upserted on
    `(profile_id, episode_id)`. The length is the download's, else
    the feed's. Undownloaded episodes take every write, mark-finished
    included.
  - **Finish rule.** A podcasts twin of AB11's settings,
    `GET|PUT /api/v1/admin/libraries/{id}/podcast-settings`, edited on
    Server → Podcasts.
  - **Sessions.** `listening_sessions.episode_id` (exactly one target):
    the playback reports take `episode_id`, with AB8's rules. Episode
    sessions show on Now Playing (under the show, admin stop revokes
    the token), in the history and stats totals, and as an Activity
    line naming "Show · Episode".
  - **D41 in the UI.** Server → Users → Profiles has an "Explicit
    podcasts" checkbox per profile (`GET /api/v1/admin/profiles`,
    `PUT …/{id}/explicit`); only admins can change it.
  - **OPML.** `GET /api/v1/podcasts/opml` is export only and admins
    only: it carries feed addresses (POD4 reading 6). Import stays
    POD4's.

  Not here: the listener pages and player (POD6), a bulk episode
  progress sync (CL2), artwork. `library_access.max_rating` is still
  enforced nowhere (a known gap outside POD5). The bundle is unchanged
  (format v1): `profiles.allow_explicit` is left out until format v2
  (D40), and `listening_sessions` stays *Proposed* (D36 open).
  *Review/fix loop, 2026-12-02: `max_rating` is now enforced (video
  ratings), and `allow_explicit` travels in format v2 (D40 decided);
  D36 is still open.* Flow:
  `podcast_api_flow.rs`. Spec: AUDIOBOOKS-PODCASTS.md "Native API
  (POD5)" (14 readings for veto).
- [x] POD6 (M) **Web**: podcast pages + the AB5 player.
  *Done 2026-11-27:* no migration (`podcasts.image_path` is POD1's).
  - **Pages.**
    - **Shows list.** A podcasts library's page lists the shows the
      profile can reach. Each card has artwork, author and this
      profile's counts, and there is a filter and Current / All.
    - **Show page** (`/podcast/{id}`). It has the description, shown
      safely, and the episode list in POD5's order. Each row has its
      state (new dot, progress ring, played check), date and length,
      or time left. An undownloaded episode is marked "plays from the
      publisher". Rows have Play, Mark as played / unplayed, and
      Download for admins.
    - **Episode page** (`/episode/{id}`). It holds AB5's player for an
      episode: back 15 s / forward 30 s, an episode-wide scrubber with
      the current chapter, next chapter, the chapter list and the show
      notes. It plays the download (Range), its AAC copy, or the
      enclosure redirect (D32 as amended). Progress goes through
      POD5's routes, and sessions through AB8's reports with
      `episode_id`.
    - **D41.** With the flag off, a profile sees no explicit show:
      not in the list, the filter, the Home tile count or the stats,
      and its pages say "Not found".
  - **Artwork.** The server fetches it into the artwork cache after
    each check and after an add, and serves it from
    `GET /api/v1/podcasts/{id}/artwork` (grant and D41 checked). It is
    never hot-linked. Only JPEG, PNG, WebP or GIF up to 20 MB is kept,
    a new address replaces the copy, and a failure names the show on
    the job, never the address.
  - **Chapters.** `GET /api/v1/podcast-episodes/{id}/chapters` reads
    the download's own chapter marks, else the feed's Podcasting 2.0
    list, server-side. Only start and title are sent, and an
    unreadable list is reported without its address.
  - **Elsewhere.**
    - The stats gain a per-show list.
    - Now Playing, the history and the admin session list link
      episodes to their page, with the show's artwork.
    - A podcasts library's Home tile counts its reachable shows.
  - **Checked.** In headless Chromium against a private instance of
    this branch with stub feeds: 68 checks, all passed. The live test
    instance predates POD1.

  Not here: the persistent player bar, the podcast Home cards,
  speed, sleep timer and keys (device settings, D35), global search
  of shows. The bundle is unchanged (format v1, D36 open). Flow:
  `podcast_pages_flow.rs`. Spec: AUDIOBOOKS-PODCASTS.md "Web pages and
  player (POD6)" (15 readings for veto).
- [x] POD7 (S) **Directory search** (Apple / Podcast Index) —
  only if **D31** wants it. *D31: yes, Apple's search API.*
  *Done 2026-11-27:* built to **D31** (Apple's search API, no key,
  admins only). No migration: `podcasts.itunes_id` is POD1's, written
  here for the first time.
  - **Search.** `POST /api/v1/admin/libraries/{id}/podcasts/search`
    `{"query", "country"?}` asks Apple's iTunes Search API
    (`parlour_catalog::podcast_directory`): 25 results, 15 s, 2 MB, store
    country US by default. Only the server asks Apple. The query is in
    the body, never in a URL or the log. A feed address typed as a query
    is refused before anything is sent, because it may hold a token.
  - **Results** carry title, author, the feed address (admins only),
    Apple's artwork (only `*.mzstatic.com`, shown with no referrer),
    genres, episode count, explicit and latest date. A result with no
    feed address says it can't be added.
  - **Already added.** A result is marked "already added" when its show
    is in this library, by Apple's id first, else by its exact feed
    address. It then links to the show's Server → Podcasts page.
  - **Add** is POD4's add with `itunes_id`. The feed is read in the
    request and stored with its first check, and the artwork is cached
    afterwards (POD6). A duplicate address or Apple id is a 409, and a
    refused feed is a 400 that stores nothing.
  - **Apple failing** is a 502 (`AppError::Upstream`) that names the
    reason, never the query.
  - **The page.** The search sits on Server → Podcasts, under the shows
    table and above "Add a show by its address". Errors show per result.
  - **Checked.** In headless Chromium against a private instance of
    this branch and a stub Apple host on the loopback: 49 checks, all
    passed. The live test instance predates POD1.

  The bundle is unchanged (format v1, D36 open). Flow:
  `podcast_search_flow.rs`. Spec: AUDIOBOOKS-PODCASTS.md "Directory
  search (POD7)" (13 readings for veto).
- [x] POD8 (S) **Up Next queue / playlists synced** — only if
  **D35** says server-synced. *D35: playlists sync (per
  profile per library); the Up Next queue stays on the device.*
  *Done 2026-11-27:* built to **D35**: playlists, collections and
  bookmarks on the server and the web. There is no server-side
  queue: the queue, speed, sleep timer and skip intervals stay on the
  device. Migration
  `20261205000000_pod8_playlists_collections_bookmarks.sql` (five
  tables).
  - **Playlists.** `/api/v1/playlists…` are a profile's own (404 to
    anyone else, admins included), per audiobooks or podcasts
    library. They hold that library's books or episodes, never
    mixed.
    - Create, rename, describe and delete. Add an entry, and remove
      one: the last removed deletes the playlist, as in ABS.
    - Reorder sends the full list of entry ids; a stale list is a 409.
    - An entry the profile can't reach (no grant, D41's flag off) is
      kept but unseen and uncounted, and returns in its place.
  - **Collections.** A library's, books only, in an audiobooks
    library. `/api/v1/collections…` serve every profile with the
    grant, each book with that profile's progress. Only admins
    change them, as ABS's update permission
    (`/api/v1/admin/collections…`, 404 to anyone else).
  - **Bookmarks.** `/api/v1/audiobooks/{id}/bookmarks…` are per
    profile per book: a book-global time and a title, one per time
    (as ABS), rename and delete. Books only (D35).
  - **Web.**
    - An audiobooks library's Collections view holds its collections
      and the profile's playlists.
    - A podcasts library's page gains a Playlists row.
    - `/playlist/{id}` and `/collection/{id}`.
    - "Add to playlist" on books, episodes and show rows; "Add to
      collection" for admins.
    - The book player's bookmarks sheet.
    - The book page honours `?play=1`.
  - **Checked.** In headless Chromium against a private instance of
    this branch: 56 checks, all passed. The live test instance
    predates POD1.

  Not here: playing a playlist through (the persistent player bar),
  the podcast Home's built-in filtered views, episode bookmarks
  (D35), the CL2 sync. All five tables are left out of the bundle
  (format v1 unchanged, D36 open). Flow: `playlists_flow.rs`. Spec:
  AUDIOBOOKS-PODCASTS.md "Playlists, collections and bookmarks
  (POD8)" (16 readings for veto).
- **Done when:** a feed added in the web UI gets new episodes on
  its own, and an episode started on one client resumes on
  another.

### Podcasting 2.0 (D51–D55, decided 2026-12-12)

The plan is REVIEW-2026-12-11 §6, with D51's order. D52 lets API
answers carry https funding links and Lightning recipients. Every
other publisher address stays hidden under POD5. D49 doesn't place
this track among the streaming stages.

- [x] P2.0-0 (M) **Namespace-aware parsing.**
  - Match `podcast:*` elements by namespace URI (quick-xml's
    `NamespaceResolver`; its `NsReader` fails a feed over one bad
    declaration), keeping the bare-prefix fallback.
  - Keep every transcript, with its `language` and `rel`.
  - Capture unparsed `podcast:*` elements (`ns_extra`).
  - Add the private-address guard (review L3) for every
    publisher-chosen URL the server fetches. *T9 (2026-12-16) built
    it: `podcasts::public_http_client`. New fetches use that
    client.*

  Fixture tests in `podcast_feed.rs`.
- [x] P2.0-1 (M) **Storage and API.**
  - Store `podcast:guid`, `medium`, funding, the value block
    (validated JSONB), the transcript list and `ns_extra` (the parser's
    `tags`), per REVIEW §6.3.
  - Fill them for feeds that haven't changed: a 304 answer skips the
    parser, so the migration clears the stored validators.
  - Show and episode answers and sync rows gain these fields
    (§6.4, within D52).
  - `coverage.rs` classifies the new columns.

  Depends on: P2.0-0.
  *Done 2026-12-23 (D132):* spec in `docs/AUDIOBOOKS-PODCASTS.md`,
  "Podcasting 2.0 storage (P2.0-1)". `timed` waits for P2.0-2, which reads
  the files. `docs/mobile-api.yaml` gains the fields when an app reads
  them, because changing it uploads a TestFlight build.
- [x] P2.0-2 (L) **Transcripts and search.**
  - A `fetch_transcripts` job runs after each feed check, with the
    feed client's limits and the L3 guard.
  - Pure parsers: Podcast Index JSON first, then VTT, SRT, then HTML
    or plain text.
  - Transcripts are kept when retention deletes the audio.
  - `GET /api/v1/podcast-transcripts/{id}?format=json|vtt`.
  - Each listed transcript's `timed`, from what was fetched.
  - A transcript search route over a GIN index.
  - The web transcript view and search.

  Depends on: P2.0-1.
  *Done 2026-12-23 (D133):* spec in `docs/AUDIOBOOKS-PODCASTS.md`,
  "Transcripts and search (P2.0-2)". The job is queued by the minute tick
  while something is due, so it also fills in old episodes. The apps show
  them too (S5).
- [x] P2.0-3 (M) **Funding.** "Support this show" links (https
  only, D52) on the web show and episode pages. Depends on: P2.0-1.
  *Done 2026-12-23:* `docs/AUDIOBOOKS-PODCASTS.md`, "Support links
  (P2.0-3)". The rundown's P2.0-3 also listed chapters in the players,
  which POD6 and the apps have, and person credits, which are in the long
  tail (P2.0-5) now.
- [ ] P2.0-4 (L) **Payments, with the mobile app** (D53, D54).
  - NWC in the app only, kept in the phone's secure storage. No web
    wallet in the first cut, and no server wallet.
  - `node` recipients by keysend, `lnaddress` recipients by
    LNURL-pay and `pay_invoice`.
  - The server keeps each profile's history, amounts and boost
    messages included (`value_payments`), synced and carried in
    bundles: a format bump. No keys, invoices, preimages or
    balances.

  Depends on: P2.0-1 and the KMP app (Phase 3).
  *The owner's go-ahead, 2026-12-25.* Spec: `docs/PODCAST-PAYMENTS.md`.
  - [x] The history on the server, in sync and in exports (D154).
  - [x] The wallet and boosts in the iPhone, iPad and Android apps (D155).
  - [x] Sats while listening: off by default, with a monthly limit (D156).
  - [ ] Try it with the owner's own wallet and a small sum.
- [x] P2.0-W **Whisper pilot: dropped (D137).** Parlour shows the
  transcripts a feed provides and makes none.
- [ ] P2.0-5 (—) The long tail, as feeds the owner follows use them.
  Not ordered by D51. *The owner's go-ahead, 2026-12-25.*
  - [x] People: who is in an episode, on the web and in the apps (D161).
  - [ ] Live episodes (liveItem) and alternate versions
    (alternateEnclosure): count the owner's shows that have them first. On
    2026-12-25 his server had no podcasts.
  - [ ] Location and comments (socialInteract): nothing asks for them yet.

## Phase 12 — Audio clients: the sync contract (`server`; API design, D33–D35 decided 2026-11-24)

**2026-11-24:** clients are Parlour's own web UI and mobile apps
(D26); offline downloads are in (D33, so CL4 goes ahead); sync
covers progress, bookmarks, sessions + stats, playlists and
collections, not the queue or speed (D35). UI spec:
`docs/UI-AUDIO-REFERENCE.md`. App-vs-video shape, iOS order, Fire
Stick audio and tablet layout: no ABS equivalent, deferred.

The server side of the future iOS (audiobooks like the
Audiobookshelf client, podcasts like Overcast — behaviour only,
clean-room), Fire Stick and tablet apps. Client code stays in
Phases 3 and 6; app shape and order is **D34**.

- [x] CL1 (M) **Device tokens for native apps**:
  `Authorization: Bearer`, long-lived, stored hashed (D7),
  listed and revocable under Settings → Devices.
  *Done 2026-11-29:* built to **D7**; server side and web page only,
  no app code. Migration `20261206000000_cl1_device_tokens.sql` (one
  table, `device_tokens`).
  - **The token.** It is a session token's kind: random, shown once in
    the answer that makes it. Only its SHA-256 hash is stored.
    - It is pinned to one of the user's profiles, whose grants and
      D41 flag gate everything it reaches.
    - It has no expiry and is never an admin.
  - **Where it works.** Bearer is accepted only on the audio listener
    routes (`crate::devices::BEARER_ROUTES`: libraries, books,
    progress, bookmarks, podcasts, episodes, streams, listening
    sessions, playlists, read-only collections, `me`, sign-out).
    Anywhere else, a bearer request is a 401.
  - **Making one.** Both ways ask for the password, plus the profile's
    PIN if it has one.
    - On the web: `POST /api/v1/auth/devices`, web session only.
    - From an app: `POST /api/v1/auth/devices/sign-in`, which first
      answers the profiles to pick from.
    - Wrong passwords and PINs count against the sign-in backoff.
  - **Listing and revoking.** Each user lists and revokes only their
    own (`GET`/`DELETE /api/v1/auth/devices…`).
  - **What revokes it.** Revoking, the app signing out, a password
    change (own, an admin's, or D38's adoption with a bundle password),
    or deleting the profile or user. Revoking is immediate, and stream
    URLs minted under the token stop with it. A disabled user's tokens
    are refused while the user stays disabled.
  - **Never leaked.** The value isn't in any list, log, Activity entry
    or bundle. `device_tokens` is left out of the bundle
    unconditionally (format v1 unchanged).
  - **Web.** Settings → Devices (`/settings/devices`): add a device and
    see its value once, with Copy; list with last use; revoke.
  - **Checked.** In headless Chromium against a private instance of
    this branch: 30 checks, all passed. The live test instance was not
    touched.

  Flow: `device_tokens_flow.rs`. Spec: AUDIOBOOKS-PODCASTS.md "Device
  tokens (CL1)" (14 readings for veto).
- [x] CL2 (M) **One sync endpoint**: `GET /api/v1/sync?cursor=`
  → changed book/episode progress, subscriptions, new
  episodes, tombstones, and the next cursor.
  *Done 2026-11-29:* built to **D35** (what syncs), **D33** (the feed
  only reads; last arrival wins) and **D41**. Server side only, no app
  code and no web page. Migration `20261207000000_cl2_sync.sql`: one
  table, `sync_tombstones`, written by triggers; and
  `listening_sessions.updated_at`.
  - **The call.** It takes a web session or a CL1 device token, and
    answers for the active profile. One list per kind:
    - book and episode progress;
    - bookmarks;
    - playlists, with their entries in order;
    - collections;
    - shows and episodes, read as D35's "subscriptions": those of the
      libraries the profile can reach;
    - listening sessions, plus the stats when a session changed.

    Each entry is the thing's whole current state. Deletions come in
    `deleted`, and the answer ends with the next cursor.
  - **What it leaves out.** The queue, speed, sleep timer and skip
    intervals (D35), stream URLs, and every publisher address.
  - **The cursor.** It holds a server-time horizon and a key of the
    profile's reach. The horizon waits for open transactions, so a
    write that commits late isn't lost.
  - **Resyncs.** No cursor, a changed reach (a grant, D41, a show's
    explicit mark), a cursor past the 90 days of tombstones, or one
    ahead of the server is answered with `reset: true` and the whole
    state. Garbage is a 400.
  - **Tombstones.** Kept 90 days and pruned on the 15-minute tick. Not
    paged: one call catches up a week, or any gap.
  - **Bundle.** `sync_tombstones` is left out of format v1; format v1
    is unchanged.

  Flow: `sync_flow.rs`. Spec: AUDIOBOOKS-PODCASTS.md "One sync
  endpoint (CL2)" (9 readings for veto).
- [x] CL3 (S) **Listening sessions**: start/progress/stop for
  audio into the P8 registry (Now Playing, Activity);
  listening-time stats only if **D35** wants them.
  *AB8 (2026-11-26) built the server side and the web player's use of
  it; CL3 is what a native client needs on top (its token, offline
  sessions uploaded later, the CL6 contract).*
  *Done 2026-11-29:* built to **D29**, **D33** (the client's time
  stored; last arrival wins), **D35** and **D41**. Server side only:
  no app code, no web page, no `docs/API-AUDIO.md` (CL6). Migration
  `20261208000000_cl3_uploaded_sessions.sql`: one column,
  `listening_sessions.uploaded_at`, and no table (format v1 unchanged).
  - **Under a device token.** CL1's allowlist already held the three
    reports, the history and the stats, so this part was verification.
    A token's session is its profile's, in Now Playing, Activity, the
    history and the stats, for books and episodes.
  - **Revoked tokens.** A revoked token's next report is a 401. Its
    open session isn't closed: it leaves Now Playing after 90 s and the
    hour's timeout closes it.
  - **Offline upload.** `POST /api/v1/listening/sessions` takes a batch
    of 1–100 closed sessions, each under an id the app made. Each
    session gets its own outcome: `created`, `updated` (last arrival
    wins), `unchanged` (a retry, nothing written) or `rejected` (with
    `invalid` / `too_old` / `not_found` / `conflict`).
  - **What an upload is.** The app's times are stored as sent. The
    session counts in the history, the stats (on the app's day) and
    Activity, and is in the CL2 feed at upload time.
  - **What it never does.** It writes no progress, so it can't rewind
    newer progress from another device. It leaves live sessions alone.
  - **Reach.** The grant and D41 are judged at upload time. A revoked
    token's upload is a 401, and nothing is stored.

  Flow: `listening_sessions_flow.rs`. Spec: AUDIOBOOKS-PODCASTS.md
  "Listening sessions (CL3)" (12 readings for veto).
- [x] CL4 (M) **Offline**: download manifests + replay of
  offline progress with client timestamps under **D33**'s
  conflict rule — only if **D33** says clients download.
  *Done 2026-11-30:* built to **D33** (ABS's offline behaviour),
  **D35** and **D41**. Server side only: no app code, no web page, no
  `docs/API-AUDIO.md` (CL6). Migration `20261209000000_cl4_offline.sql`:
  one table, `offline_file_hashes`, a hash cache left out of format v1
  (format v1 unchanged).
  - **Download manifests.** `GET /api/v1/audiobooks/{id}/download` and
    `GET /api/v1/podcast-episodes/{id}/download` list the files in
    order, each with:
    - its size and the SHA-256 of the whole file (cached by path, size
      and modification time);
    - a tokenised URL to fetch it with Range.

    Each manifest also has a `version` that changes with any file, so
    the app can tell its copy is stale. When there is nothing to fetch
    now, the answer is `downloadable: false` with a reason:
    `unavailable`, `not_downloaded` (the episode isn't on the server)
    or `changing`. Gone or out of reach (a grant, D41) is a 404.
  - **Replay.** `POST /api/v1/sync/progress` takes 1–100 records, each
    the app's state of one book or episode at its own
    `client_updated_at`. The **newer client time wins**, as ABS's own
    offline sync does, so a week-old replay can't rewind newer progress
    from another device. Each record comes back `applied`,
    `unchanged` (a retry), `stale` (with the newer progress for the
    app) or `rejected` (`invalid` / `too_old` past 90 days /
    `not_found`).
  - **Unchanged and kept apart.** The online `PUT …/progress` stays
    last-arrival-wins. Cleared progress isn't brought back by an older
    replay. Applied records are in the CL2 feed at replay time. A
    replay writes no session, and an upload no progress.
  - **Token routes.** All three routes are on `BEARER_ROUTES`. Offline
    bookmarks use POD8's routes, which are already safe to retry.

  Flow: `offline_flow.rs`. Spec: AUDIOBOOKS-PODCASTS.md "Offline
  (CL4)" (8 readings for veto).
- [x] CL5 (S) **Audio capability profiles** (AVPlayer,
  ExoPlayer on Fire OS, browsers) → direct play vs AAC
  fallback.
  *AB10 (2026-11-26) built the profiles and the fallback on the server,
  used by the web player; CL5 is what a native client needs on top: it
  names its profile (`?client=`), the profile contents are confirmed on
  real devices (AB10 readings 2–3), and the CL6 contract.*
  *Done 2026-11-30:* server side only. There is no app code, no web
  change, no migration and no `docs/API-AUDIO.md` (that is CL6).
  - **Names.** The apps send `ios`, `tvos`, `android` or `androidtv`.
    `firetv` is an alias, answered `androidtv`; `web` is the browsers'.
    No name gives AB3's answer. An unknown name is the same 400 on every
    audio route, and the message lists the names.
  - **Profiles, checked against the vendors' pages** (no device in
    hand):
    - *Android:* FLAC, in `.flac` or in Ogg, now converts. Media3 says
      ExoPlayer's FLAC needs a platform decoder from API 27, and Fire
      OS 5/6 are API 22/25. The rest of the profile is confirmed.
    - *Apple:* nothing contradicted. What still rests on general
      knowledge (`.flac`, `.wav` and `.m4b` files, URLs without an
      extension) is listed for the iOS app's first device test.
  - **Download manifests.** CL4's manifests take `?client=`. A file the
    profile can't play is listed as its AAC copy, with the copy's size
    and SHA-256. Copies are made two at a time, and the manifest answers
    `converting` until they are done, or `conversion_failed`.
  - **Under a device token, confirmed:**
    - the fallback stream: the same 6-hour token, 503 + `Retry-After`,
      revoked with the device and by an admin stop;
    - Now Playing's plan for a book and an episode.

  Flow: `audio_profiles_flow.rs`. Spec: AUDIOBOOKS-PODCASTS.md "Audio
  capability profiles (CL5)" (6 readings for veto; reading 6 lists the
  facts CL6 needs).
- [x] CL6 (S) **`docs/API-AUDIO.md`**: the contract with
  examples, written when CL2 lands.
  *Done 2026-11-30:* a docs task. There is no server change, no
  migration and no test, and format v1 is unchanged.
  `docs/API-AUDIO.md` is the contract a native audio app is built
  against. It covers:
  - signing in once (CL1);
  - the one sync call (CL2);
  - playing, with the profile names, the per-profile table, `plan` and
    the AAC fallback (AB10/CL5);
  - live and uploaded listening sessions (AB8/CL3);
  - the download manifests with a profile, and the progress replay
    (CL4/CL5);
  - progress, bookmarks, playlists and collections, and what stays on
    the device (D35);
  - errors, and the apps' first device checks.

  Each part has request and response examples. Every example was
  checked against the code, and most were run under a device token on
  a private loopback instance. The live test instance was not touched.
  - **Where the code and the spec differ, the doc follows the code:**
    - a manifest file's `delivery` is `file` without a name, not null;
    - the framework's 400 / 415 / 422 are plain text;
    - the CL1 allowlist table predates CL3/CL4.
  - **What the doc leaves open:** the books not being in the sync feed,
    the Android and Apple floors, and the device checks.

  Spec: AUDIOBOOKS-PODCASTS.md "Contract doc (CL6)" (9 readings for
  veto; readings 2 and 5 are candidates for the review/fix loop).
- **Done when:** a native client can sign in once, pull
  everything it needs in one sync call after a week offline,
  and push its progress back without clobbering newer progress
  from another device.

---

## Phase 13 — Live TV, watch-live only (`catalog`, `jobs`, `server`, `playback`, `web`; D42 decided 2026-11-29)

**2026-11-29 (owner, D42):** Live TV is **in scope**, reversing the
non-goal in D13 and ARCHITECTURE §11. What D42 settles:
- **Native M3U is the primary path:** playlist import and refresh and
  channel management inside Parlour, with depth comparable to
  Dispatcharr. It is not a Dispatcharr front-end; the owner doesn't
  really use Dispatcharr.
- **Channel selection is optional:** a playlist can be carried whole,
  or only the channels the admin picks.
- **EPG:** XMLTV guide data matched to channels, and a guide in the
  client.
- **External inputs are optional:** Dispatcharr and/or HDHomeRun can be
  added alongside native M3U. Neither is required, and neither is the
  primary path.
- **Watch-live only. DVR is decided OUT:** no recording, no DVR, no
  timeshift storage. Anything worth keeping comes through the indexers
  (Prowlarr and the *arr apps).
- **Admin-configured:** the admin adds sources when they are wanted.
  Nothing is auto-discovered and nothing is auto-enabled.

**Placement.** After Phase 12 and before the full review pass, so the
review covers it. The iOS deployment gate does not block it. The
remaining work after LTV0 is the build (LTV1–LTV10; LTV10, internet
radio, was added on 2026-12-02), the review/fix loop, and private
testing on Sullivan.

**Grounding.** The feature surface was read from Dispatcharr's public
docs (README; docs pages *M3U & EPG Manager*, *Channels*, *System*,
*Connect*), and from SiliconDust's public HDHomeRun pages (*HTTP API*,
*XMLTV Guide Data*). Only behaviour was taken, never code or wording
(clean-room rule). The Parlour side is the code as it stands on `main`
at d1c33c9:
- **Library kinds** are a CHECK list on `libraries.kind` (movies,
  shows, audiobooks, ebooks, music, podcasts). A library is reached by
  the normal `library_access` grants. ARCHITECTURE §11: a new library
  type is "a kind + a metadata provider + UI section".
- **The job queue** stores kinds as text, so a new `JobKind` needs no
  migration. Slow network work gets a worker of its own, as
  `RefreshPodcasts` does.
- **Podcast feed checks (POD2)** are the nearest thing to a playlist
  refresh. Each show has a cron schedule, hourly by default (D32). A
  once-a-minute tick queues one `refresh_podcasts` job when a show is
  due. The fetch is a conditional GET (ETag / Last-Modified).
  `consecutive_failures` raises a Dashboard notice at 3 and turns the
  schedule off at 24. A feed's address never appears in a log, a job's
  errors or a notice.
- **The scanner (C8)** never deletes rows. A file that vanished is
  marked unavailable, and only under a root that walked cleanly, so an
  unmounted disk can't mass-mark a library missing.
- **The 15-minute tick** closes stale listening sessions, prunes CL2's
  tombstones and CL4's hash cache, and runs the nightly scan and
  backup.
- **Playback** has two paths today, direct play and remux:
  - *Direct play* is Range over a file, with a 6-hour HMAC stream token
    (file + profile + expiry) or the session cookie.
  - *Remux* is `ffmpeg -c copy` into a **VOD** HLS playlist in the
    cache dir. The playlist answers 503 + `Retry-After` until FFmpeg
    has finished the **whole file**, so it can't carry an endless
    stream.
  - *Transcode* is not built (Phase 2, T1–T17 open). A transcode plan
    falls back to the file URL.
  - The web player plays HLS (native, else hls.js ^1.7.4) or a plain
    file. It has no player for MPEG-TS over HTTP.
- **Now Playing and the admin stop** run on the shared session registry
  and on revoking stream tokens.
- **Device tokens (CL1)** reach only the audio routes on
  `BEARER_ROUTES`.

### Steps

- [x] LTV0 (S) **Planning**: this spec, D42, and the two open
  questions below.
  *Done 2026-11-30:* a docs task. There is no server change, no
  migration and no test, and format v1 is unchanged.
  - **What it records.** D42 is in `docs/DECISIONS.md`.
    ARCHITECTURE §11 no longer lists Live TV as not planned (DVR still
    is), and its growth list has the Live TV shape. ROADMAP has
    Phase 13. D13's non-goal (here and in DECISIONS) and
    WEBUI-EMBY-NOTES §3 point to D42.
  - **What it leaves open.** Readings 1 and 2 below were DECISION
    NEEDED for the owner. They take D43 and D44 when answered. LTV3,
    LTV5 and LTV6 wait on them. *(Answered 2026-12-01: D43 and D44
    are decided.)*
- [x] LTV1 (M) **Schema and the `livetv` library kind.** A migration
  that widens the `libraries.kind` CHECK with `livetv`. The bundle's
  `check_constraints` and `validate_library`'s message change with it.
  A Live TV library has no root paths and is reached by the normal
  grants (reading 3). Tables, as a starting shape:
  - `livetv_sources`: per library. Holds the kind (`m3u`, `hdhomerun`;
    Dispatcharr is a preset, see LTV8), the name, and the address
    (secret-bearing, reading 5). Also the User-Agent, the max
    concurrent streams (0 = no limit), the refresh schedule (per D43),
    the ETag / Last-Modified validators, and the refresh state
    (`last_checked_at`, `last_error`, `consecutive_failures`, as
    POD1). Also the selection mode: `all` or `chosen`.
  - `livetv_streams`: what a source lists, one row per entry. Holds
    the identity key (per D43), `tvg-id`, `tvg-name`, `tvg-chno`,
    `tvg-logo`, `group-title`, the name and the URL, and `available`
    with `last_seen_at`.
  - `livetv_channels`: what the library carries. Holds the number,
    name, group, cached logo, hidden flag and guide link. It has an
    ordered list of streams (`livetv_channel_streams`), so one channel
    can fail over across sources, as in Dispatcharr.
  - `livetv_guide_sources`, `livetv_guide_channels` and
    `livetv_programmes`: XMLTV sources, the channels they list, and
    the programmes in the kept window (LTV5).

  Each table's bundle fate goes in `coverage.rs` and IMPORT-EXPORT.md
  (reading 12). Flow: `livetv_schema_flow.rs`.

  *Done 2026-12-01:* migration `20261210000000_ltv1_livetv.sql`.
  Its header comment is the column-by-column spec.
  - **The kind.** `livetv` is in the `libraries.kind` CHECK, in
    `parlour_core::LibraryKind`, in the bundle's `LibraryKind`
    (and so its `check_constraints`) and in the library API
    (`LIBRARY_KINDS`, which a unit test holds to the bundle's list).
  - **The rules.** The library API refuses folders for a Live TV
    library, and refuses changing a library's kind to or from
    `livetv`. The scanner skips a Live TV library as it skips a
    podcasts one: an empty report, with no "no paths" error. The
    bundle check and the import's options refuse paths for one.
  - **The tables.** The seven tables in the list above. Bundle fates
    are in `coverage.rs` and `docs/IMPORT-EXPORT.md` §17.
  - **Tests.** Unit tests cover the library rules and the bundle and
    import checks. `livetv_schema_flow.rs` checks the shapes and
    defaults, the kind's API rules, the grants, the scanner skip,
    the keys, checks and cascades, that a database error's message
    doesn't carry the address, and that an export carries the
    library and its grants but nothing from the `livetv_*` tables.
    It also checks that the export's dry-run import creates the
    library.
  - **Readings made in LTV1, for the owner's veto:**
    1. *`livetv` in format v1.* The value joins v1's closed set of
       library kinds, so a Live TV library (its name, no paths, its
       grants) travels like any other library. The export refuses a
       kind outside its set, so a Live TV library had to be either
       carried or skipped. Carrying it was chosen. An older server
       refuses such a bundle with an unknown-kind error rather than
       dropping the library. This is read as a new value, not a new
       shape, so no version bump. §3 says every change after XFER2
       bumps the version, so this is the reading most open to veto.
    2. *The kind is fixed.* A library can't change to or from
       `livetv`; the admin makes a new library instead.
    3. *No folders* is enforced by the API, the bundle check and the
       import options, not by a database constraint.
    4. *"Daily" is 09:00 UTC* for playlists and *09:30 UTC* for guides
       (about 04:00 and 04:30 EST), so the guide follows the
       channels. Cron in UTC, as podcasts.
    5. *`selection_mode` has no default.* LTV4's add form asks.
       Reading 7's "no channels picked" is `chosen`'s starting state.
    6. *The identity key* is written `tvg-id:<id>` or
       `name:<group>` LF `<name>`. It is not unique, because playlists
       often give an HD and an SD entry one `tvg-id`. The URL match
       uses an index on `md5(url)`, since long URLs outgrow a btree
       entry.
    7. *Beyond the starting shape:* `livetv_streams` also has
       `user_agent` and `referrer` (LTV2 carries `#EXTVLCOPT` per
       stream) and `position` (the playlist order).
       `livetv_guide_sources` has `priority` (LTV5: lower first) and
       the same refresh state as a playlist source.
       `livetv_guide_channels` has `available` / `last_seen_at`, so a
       refresh keeps guide links.
    8. *A channel number* is text, `N` or `N.N` (up to 6 and 4
       digits), so `5.10` and `5.1` stay apart. It is unique in its
       library, and NULL is unnumbered. Sort it as
       `string_to_array(number, '.')::int[]`.
    9. *A pick* is a stream being on a channel
       (`livetv_channel_streams`). A stream may feed several channels.
       Keeping a channel and its streams in one library is LTV4's
       check, not a constraint.
    10. *Guide links.* Removing a guide source clears its channels'
        links (`ON DELETE SET NULL`). No "set by hand" flag yet:
        LTV5 adds what its manual override needs.
    11. *`address` is NOT NULL.* LTV3's and LTV5's "upload a file"
        is read as refreshing an existing source from a file. An
        upload-only source would relax it.
    12. *Database errors.* A failed CHECK's message never quotes a
        value, but its detail quotes the whole row, address included.
        Code writing these tables checks its input first and never
        logs a database error's detail or Debug form. `AppError`
        already logs only the message.
    13. *No on/off flag on a source.* Whether 24 failures stop a
        source's schedule, as podcasts turn off `auto_download`, is
        LTV3's call.
    14. *Bundle fates* (reading 12). `livetv_sources`,
        `livetv_streams`, `livetv_guide_sources`,
        `livetv_guide_channels` and `livetv_programmes` are left out:
        they hold secrets or are re-fetched. `livetv_channels` and
        `livetv_channel_streams` are *proposed* for format v2, as an
        admin's work like D40's match. They would be keyed by
        (source name, identity key) and (guide source name, XMLTV
        id), since the rows they point at stay behind.
- [x] LTV2 (M) **M3U parsing**, pure and fixture-tested like POD2's
  feed parser.
  - **What it reads.** The `#EXTM3U` header with `url-tvg` /
    `x-tvg-url`. `#EXTINF` lines with their duration (`-1` for live),
    the attributes `tvg-id`, `tvg-name`, `tvg-logo`, `tvg-chno` and
    `group-title`, and the display name after the comma. `#EXTGRP`.
    `#EXTVLCOPT:http-user-agent` / `http-referrer`, carried per
    stream.
  - **How it reads.** It tolerates a BOM, CRLF, unquoted or empty
    attributes and blank lines. A URL is kept only when it is `http`
    or `https` (reading 11). A file that isn't an M3U is an error, not
    an empty list (LTV3's guard).

  *Done 2026-12-01:* `parlour_catalog::livetv_m3u`. Its module
  comment is the rule-by-rule spec. Parsing only: no fetch, no job,
  no database write, no API and no UI. There is no migration, and
  format v1 is unchanged.
  - **The shape.** `parse_m3u_bytes` / `parse_m3u` return an
    `M3uPlaylist`. It holds `guide_urls` (the header's, for LTV5),
    `entries` and `skipped` (counts by reason). Each `M3uEntry`
    maps onto a `livetv_streams` row: `identity_key` (D43 (b), as
    LTV1 writes it), `tvg_id`, `tvg_name`, `tvg_chno`, `tvg_logo`,
    `group_title`, `name`, `url`, `user_agent`, `referrer` and
    `position`. It also has the `#EXTINF` `duration`, which has no
    column. `identity_key()` is public, so LTV3 builds the same key.
  - **The errors.** `M3uError::NotM3u` is LTV3's guard. There is also
    `M3uError::HlsPlaylist` (reading 3).
  - **Tests.** Eleven unit tests over five fixtures in
    `crates/catalog/tests/fixtures/livetv/`: a typical playlist, an
    odd one (BOM and CRLF throughout), a headerless one, an HTML
    error page and an HLS media playlist. They cover the tolerances,
    the http/https rule, `#EXTGRP`, `#EXTVLCOPT`, the `-1` duration,
    the name fallbacks, the skip counts and both errors. Another test
    checks that `Debug` and the errors never show an address. The
    work touches neither the server nor the database, so there is no
    flow test.
  - **Readings made in LTV2, for the owner's veto:**
    1. *Where it lives.* In `catalog`, beside POD2's
       `podcast_feed`, not in `server`. LTV3's refresh goes beside it,
       as POD2's `podcasts` check does.
    2. *What counts as an M3U.* The first non-blank line must be
       `#EXTM3U` or `#EXTINF`, in any case. A headerless `#EXTINF`
       list is read. A bare list of URLs, or a file whose first line
       is a comment, is `NotM3u`. A bare URL list has no names to keep
       (reading 7), and accepting it would let any plain-text error
       body pass as an empty playlist.
    3. *An HLS playlist is its own error.* A file with
       `#EXT-X-TARGETDURATION`, `-MEDIA-SEQUENCE`, `-STREAM-INF` or
       `-ENDLIST` is one stream's playlist, not a channel list. It
       would otherwise read as one "channel" per segment. This error
       wasn't in the step's text.
    4. *An empty M3U is an empty list, not an error.* That covers a
       header with no entries, and a file whose entries were all
       dropped. LTV3 treats either as an empty fetch, which changes
       nothing.
    5. *`#EXTGRP` applies to the next entry only*, as VLC reads it, not
       to every entry after it. A `group-title` on the entry's own
       `#EXTINF` wins over it.
    6. *`#EXTVLCOPT` applies to the next entry only*, whether it comes
       before or after its `#EXTINF`. The `http-referer` spelling is
       also accepted. Other options, `#KODIPROP` and `#EXTHTTP` are
       ignored.
    7. *The name.* The display name, else `tvg-name`, else `tvg-id`.
       An entry with none of them is dropped and counted (`unnamed`).
       The URL is never used as a name, because it often carries
       credentials. So a bare URL line with no `#EXTINF` is dropped.
    8. *`position` counts kept entries only*: dense, from 0. A dropped
       `udp://` entry takes no number.
    9. *The URL rule.* It must be an absolute `http` or `https` URL
       with a host. The scheme is matched in any case (`HTTPS://` is
       kept). Relative, `udp`, `rtmp`, `rtsp`, `mms` and `file` URLs
       are dropped and counted (`not_http`). The text is kept as
       listed, not normalised, so LTV3's `md5(url)` match sees what
       the provider wrote.
    10. *Guide addresses.* `url-tvg` comes first, then `x-tvg-url`.
        Each is split on commas, only http/https addresses are kept,
        and each address is kept once. A second `#EXTM3U` line (from
        playlists joined end to end) adds its addresses too. They are
        secret-bearing like stream URLs (Xtream guides carry the
        account in the query), offered and never added (reading 7).
    11. *Values.* Values are trimmed, and an empty value is no value.
        The first of a repeated attribute wins. Attribute names match
        in any case. `tvg-id` and `tvg-chno` are kept as listed: LTV4
        checks a number against `N` / `N.N` when it numbers a channel.
        An unterminated quote runs to the line's end. Text that isn't
        UTF-8 is read as Latin-1, through POD2's `decode_feed_text`.
    12. *The duration is read, not used.* There is no column for it,
        and no entry is dropped for a positive duration (a VOD-style
        entry).
    13. *Secrets.* The `Debug` forms print `<redacted>` for stream
        and guide addresses. Errors quote nothing from the file.
        Dropped lines are counted, never quoted. Logo URLs are shown
        in `Debug`.
- [x] LTV3 (M) **Source refresh**, built to **D43**. A
  `RefreshLiveTv` job kind with its own worker, like `RefreshPodcasts`.
  The schedule is per source, on a tick, with a "refresh now" button.
  - **The fetch.** A conditional GET with the source's User-Agent,
    gzip accepted, and a size cap. An upload of a playlist file is
    also accepted.
  - **The guard.** A failed, empty or unparseable fetch changes no
    channel. It only records the failure (C8's rule).
  - **Failures.** `consecutive_failures` raises the Dashboard notice
    at the same threshold as podcasts. Activity gets an entry for each
    refresh.
  - **Never leaked.** The source's address and its credentials never
    appear in a log, a job's errors, a notice, Activity or web UI
    error text (reading 5).
  - **On refresh.** New, removed and changed entries are handled as
    D43 decides.

  Flow: `livetv_refresh_flow.rs`, against a local fixture server.

  *Done 2026-12-01:* `parlour_catalog::livetv_refresh` (the fetch, the
  guard, the matching and the apply; its module comment is the
  rule-by-rule spec) and `parlour_server::livetv` (the job, the tick,
  Activity and two admin routes). There is no migration, and format
  v1 is unchanged. No sources page exists yet, so the "refresh now"
  button is LTV4's; its route is here.
  - **The job.** `refresh_livetv` (`JobKind::RefreshLiveTv`) has a
    worker of its own. The once-a-minute podcast tick also queues one
    `{"trigger": "schedule"}` job when an `m3u` source is due (its
    cron, `0 9 * * *` by default, fired since `last_checked_at`),
    unless one is waiting or running. `{"source_id"}` refreshes one
    source whatever its schedule.
  - **The routes** (admins only).
    `POST /api/v1/admin/livetv/sources/{id}/refresh` queues the job
    (202; a second click returns the waiting job).
    `POST /api/v1/admin/livetv/sources/{id}/playlist` takes a file as
    the body (plain or gzip, 64 MB) and applies it at once (200, what
    it changed; 400 for a file the guard refuses).
  - **The fetch.** A conditional GET (`If-None-Match` /
    `If-Modified-Since`) with the source's User-Agent (else Parlour's),
    `Accept-Encoding: gzip`, 60 s, and a 64 MB cap on the wire and
    unpacked. Validators are stored only from a 200 that was applied.
  - **The apply** runs in one transaction. New entries get stream rows,
    and in `all` mode a channel each, with its one pick. Gone entries
    are marked unavailable and kept. Matched ones take the playlist's
    values and are `available` again. A channel follows its first
    stream's new name or group (reading 4).
  - **Failures.** A failed fetch, `NotM3u`, `HlsPlaylist` and an empty
    playlist only stamp `last_checked_at`, `last_error` and
    `consecutive_failures`. The Dashboard notice
    (`livetv_source_failing:{id}`) is a warning from 3 in a row and an
    error from 24, POD2's numbers (`FEED_FAILING_NOTICE_AT`,
    `MAX_FAILED_CHECKS`). Activity gets `livetv.refreshed`,
    `livetv.failed` or `livetv.uploaded` for each refresh. The web's
    Activity filter and job labels name Live TV; nothing else in the
    web changed.
  - **Tests.** 16 unit tests in `livetv_refresh` cover identity
    matching (shared `tvg-id`s, the URL as the second match, the key
    winning over the URL), new, gone and returning entries, what
    counts as a change, the guard, gzip and its cap, channel numbers,
    and errors that never carry an address. Three server unit tests
    cover the Activity and notice sentences. `livetv_refresh_flow.rs`
    runs against a stub playlist host. It covers the tick and job; a
    refresh that adds channels in both modes; a 304; one that drops,
    changes and adds entries; a returning entry; a failed, an
    unparseable (`NotM3u`), an HLS and an empty fetch, each leaving
    every stream, channel and pick byte-for-byte as it was; the
    notice at 3 and 24 and its clearing; "refresh now"; the upload;
    and that the token and the addresses appear in no job, notice,
    Activity entry or `last_error`.
  - **Readings made in LTV3, for the owner's veto:**
    1. *The schedule stops at 24 by the count, not a flag* (LTV1
       reading 13). A source with 24 or more failures in a row isn't
       due. "Refresh now" and an upload still work, and a refresh that
       succeeds resets the count, which restarts the schedule. That
       avoids a migration, and a switch with no page to turn it back
       on.
    2. *A channel's "unavailable" is derived, not stored.* A channel is
       unavailable when none of its streams is available. There is no
       column on `livetv_channels`, so a channel failing over across
       sources stays available while any stream is.
    3. *Matching within a shared key.* Among the streams with an
       entry's identity key, the one with the same URL is taken first,
       then the same name, then the first in stored order (available
       before unavailable, then position). *Since D182 a key that others
       have too no longer does by itself.* The URL match comes after
       every key match, and only takes streams no entry has claimed.
       An entry's key wins over another stream's URL.
    4. *A channel follows the provider until an admin changes it.* When
       a stream's name or group changes, the channels it is first on
       take the new value only where theirs still equals the old one.
       So an admin's rename (LTV4) sticks with no "set by hand" flag.
       A changed `tvg-chno` never renumbers a channel, and a changed
       logo is LTV4's (`logo_path` is untouched).
    5. *New channels' numbers.* `tvg-chno` is used when it has LTV1's
       `N` / `N.N` form and is free in the library; otherwise the
       channel is unnumbered. LTV4 brings the numbering choices.
    6. *Only entries new in a refresh become channels* in `all` mode.
       Streams already stored and unpicked aren't back-filled, and a
       returning stream keeps the channel it had. A change of mode is
       LTV4's to handle.
    7. *"Listed as new" in `chosen` mode* is a stream with no pick. Its
       `created_at` says which refresh brought it. There is no "new"
       flag.
    8. *What counts as a failure.* An empty playlist (no entries, or
       every entry dropped), `NotM3u` and `HlsPlaylist` count toward
       the 3 and the 24, like a failed fetch. A 304 is a success and
       resets the count.
    9. *The upload* is applied in the request, not queued. A refused
       file is a 400. It changes nothing, isn't counted as a failure,
       and has no Activity entry. An applied file clears the
       validators, so the next fetch reads the whole playlist rather
       than a 304 keeping the upload's listing. It leaves the refresh
       state alone, since it says nothing about the address.
    10. *POD2's fetch numbers.* 64 MB cap, 60 s timeout, 15 s to
        connect. Gzip is unpacked (by `flate2`, already in the lock)
        when it is sent `Content-Encoding: gzip` or the body starts
        with gzip's magic number (a `.m3u.gz`). Other encodings are
        refused. Fetch errors are fixed sentences: reqwest's error is
        read only for its kind, never for its text. That is stricter
        than POD2's `without_url()`.
    11. *Activity volume.* Every refresh writes one entry per source,
        a 304 and a daily scheduled one included. Job entries are
        system entries: the job doesn't record who clicked "refresh
        now" (`trigger: manual` in the detail).
    12. *Tuner sources* (`hdhomerun`, LTV8) aren't refreshed. The
        schedule skips them, "refresh now" and the upload answer 400,
        and a job naming one lists it as not refreshed yet.
    13. *The header's guide addresses aren't stored* (there is no
        column for them). LTV5 reads them from the source when it
        offers them.
    14. *Applies in one library take turns.* The apply locks the
        library's row (`FOR NO KEY UPDATE`), so a refresh and an upload
        can't race for a channel number.
- [x] LTV4 (M) **Channel management** (admin), Server → Live TV.
  - **Sources.** Add, edit and remove sources. Each shows its refresh
    state and channel counts.
  - **Selection** (optional). `all` carries every available entry.
    `chosen` carries only what the admin ticks, with
    tick-all-in-group and ordered include/exclude filters (a regex on
    group, name or URL, as Dispatcharr's are).
  - **Numbering.** The provider's `tvg-chno`, a manual number, or "next
    free from N".
  - **Editing.** Rename, regroup, reorder and hide a channel. Bulk
    actions work over a selection.
  - **Failover.** The admin can merge streams from several sources into
    one channel, in failover order.
  - **Logos.** Fetched into the artwork cache, as POD6 does. Pages
    never load the provider's address.

  Flow: `livetv_channels_flow.rs`.

  *Done 2026-12-01:* `parlour_catalog::livetv_channels` (the rules:
  numbers, filters, carrying streams, the address summary, logos; its
  module comment is the spec) and `parlour_server::livetv_admin` (the
  routes), with three admin pages under Server → Live TV. There is no
  migration and no new job kind, and format v1 is unchanged. LTV3's
  `all`-mode step now calls `livetv_channels::backfill_in`.
  - **The routes** (admins only; everyone else gets the admin 404).
    Sources: `GET`/`POST /api/v1/admin/livetv/libraries/{id}/sources`
    (the list with refresh state and counts; add, 201, which queues the
    first refresh), `GET`/`PUT`/`DELETE
    /api/v1/admin/livetv/sources/{id}` (detail with streams and groups;
    edit; remove), and `POST …/sources/{id}/selection` (`tick`,
    `untick` or `preview`, by stream ids, whole groups and/or ordered
    filters, with a numbering choice). Channels: `GET
    …/libraries/{id}/channels`, `PATCH /api/v1/admin/livetv/channels/{id}`
    (name, group, number, hidden), `PUT …/channels/{id}/streams` (the
    failover order), `POST …/channels/{id}/merge`, `POST
    …/libraries/{id}/channels/bulk` (hide, show, group, `number_from`,
    `provider_numbers`, `clear_numbers`, remove), `POST
    …/libraries/{id}/channels/order` (reorder) and `POST
    …/libraries/{id}/logos` (queue a logos pass, 202). A cached logo is
    served at `GET /api/v1/livetv/channels/{id}/logo`.
  - **The pages.** `/admin/livetv` lists a library's sources (host,
    mode, counts, last refresh, status and last error, next refresh,
    "Refresh now" wired to LTV3's route, Remove) and the add form,
    whose mode radios start unpicked. `/admin/livetv/sources/{id}` has
    the settings (the address is write-only), "Refresh now", the file
    upload, and in `chosen` mode the ticking: per stream, per group,
    and an ordered filter list with Preview. `/admin/livetv/channels`
    has the channel table with cached logos, the inline editor
    (number, name, group, hidden, failover order), up/down, and the
    bulk bar with merge. The sidebar links Live TV, and the failing
    source notice links its source.
  - **Logos.** The `refresh_livetv` worker caches them: after each
    applied refresh, and in a `{"logos": <library>}` job that the
    upload, a tick, a switch to `all`, a merge, a new failover order
    and "Fetch logos" queue. A logo is kept at
    `ARTWORK_DIR/livetv/<channel>/logo-<16 hex>.<ext>`. A failure is
    listed on the job by the channel's name, never the address.
  - **Tests.** 11 unit tests in `livetv_channels` (number form and
    sort, next free, reorder, provider numbers, numbering modes,
    filter order and semantics, refused filters, the address summary,
    logo keys and routes, a logo error with no address) and 4 in
    `livetv_admin` (the source DTO hides the address, next refresh,
    input checks, `null` against absent). `livetv_channels_flow.rs`
    runs against a stub host. It covers the add form's checks; the
    first refresh; ticking by stream and group; filter preview and
    tick; untick; a manual number (`007` is `7`, a taken one is a
    409); next free from N; provider numbers; clearing; two reorders;
    rename, regroup, hide; bulk show, hide, group and remove; an
    admin's rename surviving a refresh while an untouched channel
    follows; both mode changes; a merge across two sources, a new
    failover order, and availability from the other stream; a logo
    cached, served and not fetched again; an SVG refused by name; an
    upload queueing logos; removing a source; and no token or stub
    address in any response, job or Activity entry.
  - **Readings made in LTV4, for the owner's veto:**
    1. *A change of mode* (LTV3 reading 6). `chosen` → `all` gives a
       channel to every available stream of the source that is on
       none, in playlist order, numbered by its free `tvg-chno`.
       Unavailable ones wait until they return. `all` → `chosen`
       keeps every channel and pick; from then on new entries arrive
       unpicked. In `all` mode a refresh now also back-fills any
       available stream on no channel (a returning one included),
       not only the entries new in it. That replaces LTV3 reading 6.
    2. *`all` mode unticks nothing.* An untick, a bulk remove or a
       failover edit that would leave an available stream of an `all`
       source on no channel is refused (409, saying to hide the
       channel or switch to `chosen`). Ticking in `all` mode is a 409
       too; Preview still works.
    3. *Filters are a way of ticking, not a stored rule.* They are
       applied when the admin ticks, unticks or previews, and are not
       saved, so new entries in `chosen` mode still arrive unpicked
       (D43 (c)). The first filter that matches decides. A stream no
       filter matches is left out when the list has an include, and
       taken when it has only excludes. Patterns ignore case and match
       anywhere unless anchored; no group matches as `""`. The limits
       are 50 filters and 500 bytes a pattern, with Rust's `regex`
       (no backtracking). An error names the filter by its position,
       never its pattern.
    4. *Numbers are normalised.* The major part loses its leading
       zeros (`007` is `7`, `05.1` is `5.1`), and the minor part is
       kept as written (`5.10` and `5.1` differ). A manual number
       that is taken is a 409 naming its holder. "Next free from N"
       counts in whole numbers, and `5.1` doesn't take `5`.
    5. *The order is the number.* There is no sort column. A reorder
       deals the moved channels' own numbers out again in the new
       order, so no other channel moves. An unnumbered channel in a
       reorder takes the next free whole number after the highest one
       dealt (from 1). The page's ↑/↓ swaps two neighbours.
    6. *"Use provider numbers"* gives each selected channel its first
       stream's `tvg-chno` when that is free. Otherwise it keeps its
       own number while that is still free, else it is unnumbered. A
       changed `tvg-chno` still never renumbers on its own (LTV3
       reading 4).
    7. *An admin's rename or regroup sticks with no "set by hand"
       flag.* LTV3's rule (follow only while the channel's value
       equals the stream's old one) is enough; the flow shows it. An
       admin who sets a channel back to the provider's current value
       hands it back to the provider.
    8. *A merge* puts the other channels' streams after the target's
       own, in the order named, and removes those channels (their
       numbers are freed, their logos deleted). One stream may sit on
       more than one channel. A channel fails over across at most 50
       streams. Removing a source deletes only the channels it leaves
       with no stream.
    9. *A channel's logo* is the `tvg-logo` of its first stream, in
       failover order, that names one. It is fetched with Parlour's
       User-Agent, not the source's. POD6's size cap and image types
       apply, so an SVG is refused. A copy is fetched again only when
       the address changes or the file is gone. A failed fetch keeps
       the old copy, and a channel whose streams name no logo loses
       it. The logo route serves admins, and profiles with a grant
       when the channel isn't hidden.
    10. *Logos ride the refresh worker.* There is no new job kind. A
        logos job is a `refresh_livetv` job with a `logos` payload, so
        while one waits the scheduled tick holds off for a minute, as
        it does for any waiting refresh.
    11. *What a page shows of an address* is its host (and port), and
        "credentials present" when it has a user name, password or a
        query string. A token in the path can't be told apart, so it
        isn't flagged. The address is write-only on the edit form. A
        new address clears the validators, the last error and the
        failure count, which restarts a stopped schedule.
    12. *Add and remove.* `selection_mode` must be sent (400
        otherwise) and the form's radios start unpicked. A tuner
        (`hdhomerun`) source is refused until LTV8. Adding queues the
        first refresh at once. Source names are unique in a library
        (409).
    13. *Activity.* Adding, changing and removing a source each write
        an entry (`livetv.source_added`, `livetv.source_changed`,
        `livetv.source_removed`). A change names only the fields that
        differ. Channel edits and ticks write none: they are frequent
        and say nothing about the provider.
    14. *Ticking.* An unavailable stream isn't ticked (it is counted
        and left). An untick takes the stream off every channel it is
        on and removes the channels left with none. A tick numbers by
        the provider's `tvg-chno` unless the admin picks "next free
        from N" or none.
- [x] LTV5 (M) **EPG (XMLTV)**, built to **D43** for its refresh.
  - **Sources.** An XMLTV source is a URL (`.xml` or `.xml.gz`; `flate2`
    becomes a direct dependency) or an uploaded file. A playlist's
    `url-tvg` is offered as a suggestion and is never added by itself
    (D42).
  - **Parsing.** A streaming quick-xml parse of `<channel>`
    (id, display names, icon) and `<programme>`: start and stop with
    their offsets, title, sub-title, desc, category, episode-num,
    icon. It is fixture-tested on a large file.
  - **The window.** The kept window is about 6 hours back and the
    source's days ahead. The 15-minute tick prunes what has passed. A
    failed refresh keeps the old guide.
  - **Matching.** First `tvg-id` to the XMLTV channel id. Then a
    normalised display name, ignoring case, punctuation and quality
    suffixes such as `HD` and `FHD`. The admin can override any
    channel by hand. Unmatched channels are listed. With several
    sources, the admin sets their priority.

  Flow: `livetv_guide_flow.rs`.

  *Done 2026-12-01:* `parlour_catalog::livetv_xmltv` (the parse, pure),
  `parlour_catalog::livetv_guide` (the refresh, the window, matching and
  the playlists' suggestions) and `parlour_server::livetv_guide` (the job,
  the tick, Activity and the routes), with one admin page,
  `/admin/livetv/guide` (Server → Live TV → "Guide (XMLTV)"). Each
  module comment is its rule-by-rule spec. Migration
  `20261211000000_ltv5_guide.sql` adds `livetv_channels.guide_match`
  (LTV1 reading 10's "set by hand" flag). New job kind
  `refresh_livetv_guide`. Format v1 is unchanged. No new dependency:
  `flate2` and `quick-xml` were already direct dependencies of `catalog`
  (LTV3, XFER6).
  - **The routes** (admins only; everyone else gets the admin 404).
    Guide sources: `GET`/`POST
    /api/v1/admin/livetv/libraries/{id}/guide-sources` (by priority, with
    refresh state and counts; add, 201, by `address` or by a
    `suggestion` `{source_id, key}`, which queues the first refresh),
    `GET …/libraries/{id}/guide-suggestions` (the playlists' `url-tvg`,
    by host and key), `GET`/`PUT`/`DELETE
    /api/v1/admin/livetv/guide-sources/{id}`, `POST
    …/guide-sources/{id}/refresh` (202) and `POST
    …/guide-sources/{id}/guide` (the file as the body, plain or gzip;
    200, or 400 for a file the guard refuses). Matching: `GET
    …/libraries/{id}/guide` (every channel with its link, how it was
    made, its guide channel and source, what is on now, and the
    counts), `GET …/libraries/{id}/guide-channels?q=` (the picker, up to
    100), `PUT /api/v1/admin/livetv/channels/{id}/guide` (`{"link":
    "auto" | "none" | "manual", "guide_channel_id"?}`) and `POST
    …/libraries/{id}/guide/match` ("Match again"). LTV4's channel list
    now carries `guide_match`.
  - **The job and ticks.** `refresh_livetv_guide` has a worker of its
    own. The once-a-minute podcast tick queues one `{"trigger":
    "schedule"}` job when a guide source is due (its cron, `30 9 * * *`
    by default; under 24 failures in a row), unless one is waiting or
    running; `{"guide_source_id"}` is "refresh now". The 15-minute tick
    prunes programmes that ended before the window. Activity gets
    `livetv.guide_refreshed`, `livetv.guide_failed` or
    `livetv.guide_uploaded` per refresh, and
    `livetv.guide_source_added` / `_changed` / `_removed`. The notice
    `livetv_guide_failing:{id}` is a warning from 3 failures in a row
    and an error from 24, and links to the guide page. The web's job
    label and notice link name the guide.
  - **Tests.** 8 unit tests in `livetv_xmltv` over the fixture
    `crates/catalog/tests/fixtures/livetv/guide.xml` (odd cases on
    purpose: offsets, no `stop`, duplicates, CDATA and entities,
    Latin-1, a channel listed twice, an unlisted channel, every skip
    reason) and a generated large guide (250 channels × 8 days of
    half-hour programmes, about 24 MB of XML, gzipped; 0.5 s in a
    release build): times, episode labels, gzip, the cap, what isn't a
    guide, and errors that quote nothing. 9 in `livetv_guide`
    (normalisation, `tvg-id` before name, priority, unavailable guide
    channels, links by hand, the window and its replacement point, the
    guard, fetch errors in the guide's words, no address in a
    suggestion or a row) and 4 in the server module plus one in
    `notices` (the DTO hides the address, the 09:30 schedule, input
    checks, the sentences). `livetv_guide_flow.rs` runs against a stub
    host: the suggestion offered and added by key; the add form's
    checks; a gzipped guide applied to the window with links by
    `tvg-id` (ignoring case) and by name (`FHD` ignored) and one
    unmatched; what is on now; a 304; one Activity entry per refresh;
    two guides and a priority change; links by hand kept across a
    refresh and handed back; a 503, an HTML page, a cut-off guide and
    an empty one each leaving every guide row as it was; the notice and
    its clearing; a dropped guide channel keeping its link and its
    programmes; replacement from the first new start; an upload and a
    refused one; a playlist refresh's new channel matched at once; the
    prune and the tick; removing a guide; and no token or stub address
    in any response, job, notice, Activity entry or `last_error`.
  - **Readings made in LTV5, for the owner's veto:**
    1. *A job kind of its own.* A guide is large and slow (minutes for a
       national one), so it gets `refresh_livetv_guide` and its own
       worker rather than riding `refresh_livetv` as LTV4's logos do. A
       guide refresh never holds up a playlist's.
    2. *Size and time.* 256 MB on the wire, 512 MB unpacked, 5 minutes
       all told (a playlist's are 64 MB and 60 s). The fetched body is
       held in memory; the parse streams over it and keeps only the
       window, so a guide much larger than the window costs time, not
       memory.
    3. *The window* is 6 hours back to the source's own days ahead, up
       to 14 days. A programme is kept when it ends after the start and
       starts before the end. The 15-minute tick deletes those that
       ended at or before 6 hours ago.
    4. *What a refresh replaces.* For each guide channel the file has
       programmes for, the stored ones that end after the first new
       start are replaced; what aired before it stays until it is
       pruned. A guide channel with no programme in the file keeps its
       old ones until they age out. A guide channel the file no longer
       lists is marked unavailable and kept (LTV1 reading 7).
    5. *Parsing.* A time with no offset is UTC (the XMLTV DTD's rule);
       seconds, minutes and hours may be left off. A programme with no
       `stop` ends at the channel's next start, and the last such one
       is dropped. A second programme at the same start is dropped (the
       first is kept). The first `title`, `sub-title` and `desc` are
       kept whatever their `lang`. Categories are kept once each, up to
       10. `episode-num` keeps `onscreen` as written, else `xmltv_ns` as
       `S1 E5`; other systems (`dd_progid`) are ids and aren't kept.
       Only `http`/`https` icons are kept. Text that isn't UTF-8 is
       read as Latin-1. Titles are cut at 500 characters and
       descriptions at 4000. A programme on a channel the file doesn't
       list gives that channel a row with no display name, so a
       `tvg-id` can still match it.
    6. *What counts as a failure.* A failed fetch, a file that isn't
       XMLTV (its root isn't `<tv>`), broken or cut-off XML, and a guide
       with no channel count toward the 3 and the 24 and change no row
       (LTV3 reading 8's rule). A guide with channels but no programme
       in the window is applied: its channels can still be matched. A
       304 is a success.
    7. *Matching order.* A `tvg-id` match in any guide beats a name
       match in a higher one. Within each, the lower priority number
       wins, then the source's name. A `tvg-id` is compared ignoring
       case and outer spaces. The names tried are the channel's own
       (the admin's), then its streams' `tvg-name`s and names. Several
       channels may share one guide channel (an HD and an SD feed).
    8. *The normalised name* is lower case, with every character that
       isn't a letter or digit read as a space, trailing quality words
       dropped (`hd`, `fhd`, `uhd`, `sd`, `hq`, `lq`, `4k`, `8k`,
       `hevc`, `h264`, `h265`, `x264`, `x265`, `720p`, `1080p`,
       `1080i`, `2160p`, `50fps`, `60fps`, `raw`), then the spaces
       removed. So `BBC One HD`, `bbc one [FHD]` and `BBC-One` are one
       name, and `+1` channels stay apart. A name made only of quality
       words keeps them.
    9. *A link by hand* is `guide_match = 'manual'`, to a guide channel
       or to "no guide". Matching never touches it; "Automatic" hands
       it back. Removing a guide source hands every link into it,
       by hand or not, back to automatic matching.
    10. *An automatic link that stops matching.* When its guide channel
        is only unavailable (the guide dropped it) and nothing else
        matches, the link is kept, since it may come back. When another
        available guide channel matches, the channel moves to it.
        Otherwise the link is cleared and the channel is listed as
        unmatched.
    11. *When matching runs:* after every applied guide refresh or
        upload, every applied playlist refresh or upload, a priority
        change, a guide removal, a link set back to automatic, and
        LTV4's tick, switch to `all`, channel edit, failover order and
        merge; and on "Match again".
    12. *Suggestions are read live.* LTV3 reading 13 stores no guide
        address, so "Suggest from my playlists" fetches each M3U
        playlist once (unconditionally; its validators and failure
        count untouched). A suggestion is shown by its playlist, host
        and "credentials present", and added by a key (the first 16
        hex digits of the address's SHA-256): the server reads the
        playlist again for the address, so it never passes through the
        page. An uploaded playlist offers nothing, since it isn't kept.
    13. *Activity and the notice* follow LTV3: one entry per refresh,
        a 304 and a scheduled one included, and one per add, change,
        removal and upload. Links set by hand write none, as LTV4's
        channel edits don't. The failed entry and the notice say the
        old guide is kept.
    14. *Secrets.* Pages never see a guide's address or an icon's
        (`has_icon` only); the host and "credentials present" are
        shown, as LTV4 reading 11 has it. Every failure is a fixed
        sentence. The priority is 0–1000.
- [x] LTV6 (L) **Live playback**, built to **D44** (proxied remux,
  no direct path).
  - **Session.** A channel's playback-info and stream routes are under
    a channel-scoped stream token, the same HMAC with a channel in
    place of a file. Sessions are in Now Playing and Activity, with a
    `channel_id`, as POD5 gave sessions an `episode_id`. The admin stop
    works on them.
  - **No watch state.** A live session writes no `user_data`: no
    position, no Continue Watching.
  - **Limits.** Each source has its max streams; an HDHomeRun's is its
    `TunerCount`. At the limit the viewer gets a clear "all tuners /
    connections in use" answer. An HDHomeRun's own 503 / error 805
    reads the same.
  - **Failover.** When a stream fails to start, the next stream in the
    channel's order is tried.
  - **Codecs.** A channel whose codecs the client can't decode says so,
    with the reason. There is no transcode until Phase 2's T3 (reading
    9).
  - **D44 is proxied.** One upstream per channel is shared by its
    viewers. FFmpeg runs as a **live** runner, separate from the VOD
    remux cache: a sliding-window playlist, scratch space in the cache
    dir, stopped after an idle grace period. The full FFmpeg command
    is logged with the address redacted.

  Flow: `livetv_playback_flow.rs`.

  *Done 2026-12-01:* `parlour_server::live_runner` (the live runner:
  one run per watched channel, failover, limits, the upstream, ffmpeg's
  lifecycle and scratch space) and `parlour_server::livetv_play` (the
  routes), with the sessions in `parlour_server::playback` and the codec
  rule in `parlour_playback::live_refusal`. Each module comment is its
  rule-by-rule spec. No migration (sessions are the in-memory registry,
  as video's are), no new dependency, no new job kind. Format v1 is
  unchanged. Web: the Now Playing card shows a live session (its
  number, name and logo, "Watching · live TV", no position, the plan
  as "Live HLS (copied)"); it was not tried in a browser. There is no
  viewer page yet: LTV7 builds the player, the channel list and the
  guide route.
  - **The routes** (a profile with a grant to the channel's library, the
    channel not hidden; an admin, any channel; everyone else a 404):
    `GET /api/v1/livetv/channels/{id}/playback-info?client=&network=`
    starts the channel or joins its run, waits for its first playlist,
    and answers `{channel_id, name, number, logo_url, stream_kind:
    "hls", stream_url, live, window_secs, video, audio}`; `GET
    /api/v1/livetv/channels/{id}/hls/{playlist.m3u8 | seg-N.ts}?token=`
    serves the live window. The answers that aren't a stream: **503
    `all_tuners_in_use`** ("All tuners / connections for this channel
    are in use…"), **422 `unplayable`** (the codecs, named, and why),
    502 (nothing started), 409 (no stream), 503 `unavailable` (still
    starting after 45 s). The HLS is 503 with `Retry-After` while a run
    starts and 404 once it has stopped.
  - **Sessions:** `POST /api/v1/playback/{start,progress,stopped}` take
    `channel_id` in place of `item_id`. Now Playing lists the session
    with `item_kind: "livetv_channel"`, `channel_id` and
    `channel_number`; Activity has `playback.start`, `playback.stop`
    and `playback.stopped_by_admin`, each with `channel_id` in its
    detail. No `user_data` row is written.
  - **Tests:** unit tests for the token scope, the no-watch-state rule,
    the failover order, the limits and busy answers, the ffmpeg command
    and its redaction, the reading of ffmpeg's output, the codec rule,
    and the runner's lifecycle against a local upstream and a stand-in
    ffmpeg (failover → live → idle stop → scratch removed; a full source
    and an 805 read busy; a stall ends a run; nothing to play). `livetv_playback_flow.rs`
    runs the real ffmpeg on MPEG-TS made at the start, streamed slowly
    by a local stub (`.example.test` for the dead host): access,
    failover, the scoped token, one shared upstream, sessions, the admin
    stop, codecs, both limits, the idle stop, an HLS upstream, hidden
    channels, and no address in any answer, Activity entry or log line.
  - **Readings made in LTV6, for the owner's veto:**
    1. *Parlour opens the upstream, not ffmpeg.* It reads the status
       itself (so a busy tuner is told from a dead link) and pipes an
       MPEG-TS body into ffmpeg's stdin: one connection, so one tuner,
       and the address never reaches ffmpeg's command line. A body that
       starts `#EXTM3U` (an HLS upstream) is handed to ffmpeg by
       address instead, since ffmpeg fetches its segments; the logged
       command shows `<address>` and `<referrer>` there. ffmpeg's own
       output is read for the codecs and never logged.
    2. *The live HLS* is MPEG-TS segments (not the VOD remux's fMP4,
       since live sources are TS already and the copy keeps their
       packets as they came), 4 seconds each, 6 in the window: 24
       seconds to pause or rewind into (D42). Segments are deleted as
       they leave the window.
    3. *playback-info waits* for the first playlist (up to 45 s), so the
       URL it gives plays at once. Each stream gets 10 s to answer and
       20 s to a first segment before the next is tried.
    4. *What "fails to start" means:* the stream can't be reached,
       answers anything but 2xx, sends nothing, or ffmpeg stops or
       writes no first segment in time. Unavailable streams (D43 (d))
       and non-http(s) ones are skipped.
    5. *Busy* is a source at its `max_streams` (it isn't asked), a 503,
       or `X-HDHomeRun-Error: 805` on any status. A busy stream is
       skipped and failover goes on; when nothing started and anything
       was busy, the answer is "all tuners / connections in use",
       otherwise "none of its streams could be started". Other provider
       statuses (403, 429, the 458 some panels use for "too many
       connections") read as plain failures. The limit is counted in
       the server's memory: one connection per running channel.
    6. *An HDHomeRun's limit* is its source's `max_streams`. LTV8 fills
       it from `discover.json`'s `TunerCount`; until then the admin
       sets it.
    7. *Codecs.* The web player gets H.264 with AAC or MP3, narrower than
       the VOD web profile, because TS segments go through hls.js on
       every browser. MPEG-2, HEVC and AC-3 are refused with the reason
       (reading 9). A native client (`?client=`) gets the native sets.
       The codecs are read from ffmpeg's report of its input, with no
       separate probe (a second connection a tuner may not have). A run
       started only for a refused viewer is stopped at once.
    8. *The idle grace* is 60 seconds since the last playlist or
       segment request: a server constant, not a setting (tests shorten
       it). A run handed out but not yet fetched has the same grace.
    9. *No automatic reconnect.* An upstream that ends ends the run, and
       so does one that stalls (no new segment for 30 seconds, while
       viewers would otherwise poll a frozen playlist for ever); the HLS
       then answers 404 and the player asks playback-info again, which
       starts a new run (so a changed URL applies, D43 (e)).
    10. *The admin stop* revokes that profile's channel tokens; the
        channel plays on for others and stops after the idle grace when
        nobody is left. The served playlist puts the token on every
        segment line, so a stopped viewer's segments are refused too.
        A session cookie with access also opens the HLS, as for video.
    11. *Access* is the library grant and the channel not hidden; an
        admin plays any channel (LTV4's logo route rule). The routes
        take a web session; no native bearer routes yet (reading 10).
    12. *Sessions are the video registry's*, in memory, not
        `listening_sessions`. A channel isn't a media item, so Activity
        carries `channel_id` in the detail, not as the item. Progress
        reports keep the session alive and their position is ignored.
    13. *The token's scope* is a new `scope: "channel"` claim. A file's
        token has none, so every token minted before LTV6 still works,
        and neither kind opens the other's routes.
    14. *Scratch space* is `<cache>/live/<channel>/<run>`, emptied before
        each attempt and removed when the run ends; `<cache>/live` is
        cleared when the server starts.
    15. *The request* sends the stream's own `#EXTVLCOPT` User-Agent,
        else its source's, else Parlour's, and its Referer; it follows
        up to 5 redirects.
- [x] LTV7 (L) **Web: channels, guide and the live player.**
  - **Sidebar.** A Live TV section for profiles with a grant.
  - **Channels.** A list with what's on now and next.
  - **Guide.** A grid of channels down and time across, with "now"
    marked, a day picker, and programme detail.
  - **Live mode** in the player. It has no seek bar beyond the live
    window. There is no autoplay-next, no skip, no still-watching
    prompt and no progress. Channel up/down and a now/next overlay.

  Checked in headless Chromium against a private instance with a
  fixture playlist and guide.

  *Done 2026-12-02:* `parlour_server::livetv_viewer` (the viewer routes,
  the channel order, now/next and the programme icon cache; its module
  comment is the rule-by-rule spec) and the web: `$lib/liveMode` (the
  live player's rules, pure), `$lib/ProgrammeDialog.svelte`, the pages
  `/livetv` (Channels), `/livetv/guide` (Guide) and `/watch/live/{id}`
  (the live player), and the sidebar's Live TV section. No migration,
  no new job kind, no new dependency; format v1 is unchanged. The web
  gets a test runner of its own with no dependency: `npm test` runs
  `node --test` over `web/tests/liveMode.test.mjs` (Node's own type
  stripping reads the `.ts`), and CI's web job runs it.
  - **The routes** (a web session with a profile; LTV6's access rule:
    a grant to the channel's library and the channel not hidden, or an
    admin; anyone else a 404 or an empty list):
    `GET /api/v1/livetv/channels?library=` (in channel order, each with
    its logo route, `hidden`, `has_guide`, and `now` / `next`), `GET
    /api/v1/livetv/channels/{id}` (the same with `up` and `down`, each
    `{id, number, name}`), `GET /api/v1/livetv/guide?library=&from=&to=`
    (every channel with its programmes overlapping the stretch, RFC 3339
    times, by default the half hour now is in and three hours on, at
    most 36 hours; with `first_start` and `last_end` for the day picker;
    400 for a bad, backwards or too long stretch), `GET
    /api/v1/livetv/programmes/{id}` (with its description) and `GET
    /api/v1/livetv/programmes/{id}/icon` (Parlour's cached copy; 404
    when there is none to be had). A programme brief is `{id, title,
    subtitle, episode, categories, starts_at, ends_at, icon_url}`;
    `icon_url` is always Parlour's route, never the guide's address.
  - **The pages.** The sidebar's **Live TV** section (Channels, Guide;
    a pair per library when the profile has several) replaces the Live
    TV library's entry under Libraries, and `/library/{id}` of a Live
    TV library opens its channels. **Channels** lists each channel with
    its logo, number and name, what is on now (its times and how far
    through it is) and what is next, a group filter when there are
    groups, and "No guide information" for an unmatched channel; a
    channel opens the player, a programme its detail. **Guide** is
    channels down and time across (280 px an hour), with sticky channel
    and time columns, a "Now" flag and a line down every row, a day
    picker (Today, Tomorrow, then each later day the guide reaches, up
    to 8), and programme detail on a click (title, episode, sub-title,
    day and times, categories, description, the icon, and "Watch now"
    or "Watch {channel}"). **The live player** has its own controls
    (play/pause, CH − / CH +, a bar over the live window only, the
    LIVE / "−12 s" button that goes back to live, Info, mute, volume,
    full screen), the now/next overlay, and keys (space, ←/→ 5 s in the
    window, L, Page Up / Page Down and a remote's channel keys, I, M,
    F). A channel its codecs keep from the browser shows the server's
    reason (LTV6's 422) with "Try again" and the next channel.
  - **Tests.** 6 unit tests in `livetv_viewer` (channel order,
    up/down wrapping, now/next with a gap and an overlap, the guide's
    stretch and its limits, the icon route in place of the address, the
    icon cache's key and its retry wait), and 9 web tests in
    `web/tests/liveMode.test.mjs` (no item-player features; the window
    from `seekable`; seeks held to it; LIVE and how far behind; channel
    keys; programme progress; placing programmes on the time line; the
    day picker; today's and later days' stretches).
    `livetv_viewer_flow.rs` uploads a playlist and an XMLTV guide through
    LTV3's and LTV5's admin routes and runs against a local icon stub
    (`.example.test` for the dead host): no grant sees nothing (and
    fetches nothing); the list's order, now/next, a gap, a channel
    with no guide and the hidden one (absent for a viewer, marked for
    an admin); up/down wrapping and skipping the hidden channel; the
    grid's default stretch, a whole day, an offset time, the 400s and
    the picker's range; a programme's detail and one only a hidden
    channel shows; icons fetched once and shared, a dead host and a
    page that isn't an image each a 404 not asked again, the prune; and
    no token, `.example.test` host or stub address in any answer.
  - **Checked in headless Chromium** (chrome-headless-shell 151) against
    a private instance whose playlist and guide came from a local stub
    (ffmpeg making live MPEG-TS per request: three H.264/AAC channels
    and one MPEG-2/AC-3), all through the real refresh jobs: 46 checks
    passed. The sidebar, the channel list (order, now/next, the
    no-guide row, the cached logo), the programme dialog and its
    cached icon; the guide (order, today scrolled to now with the Now
    line on every row, the day picker, Tomorrow from midnight with no
    line, the detail); the player (real H.264 playing through hls.js,
    no browser controls, the overlay when the picture starts and fading,
    no item-player feature on the page, rewinding stopping at the
    window's start, a seek past live held to the edge, L back to live,
    Page Up in place of the history entry, the MPEG-2/AC-3 channel
    refused with its reason, "Next channel", wrapping both ways, presses
    made while tuning, two quick presses); the upstream dropped and the
    channel started again by itself; the admin stop shown; a Live TV
    library page opening its channels; an admin seeing the hidden
    channel; no console error; and no request from the browser to the
    provider or carrying its token.
  - **Readings made in LTV7, for the owner's veto:**
    1. *Lists follow LTV6's rule.* A list holds exactly the channels its
       caller could open one by one: a viewer never sees a hidden
       channel; an admin sees it, marked "Hidden", in the list, the
       guide and channel up/down. A profile with no grant gets an empty
       list, not a 404.
    2. *The sidebar.* A Live TV library leaves Libraries for a Live TV
       section of its own (Channels, Guide); its `/library/{id}` (and
       its Home tile) opens Channels.
    3. *Channel order and up/down.* LTV4's order (by number, `5` <
       `5.1` < `5.10`, then the unnumbered by name). Up is the next in
       the channel's own library, down the one before, wrapping round
       at either end as a TV does.
    4. *Now and next.* "Now" is the first programme airing; "next" is
       the first to start after now. A gap in the guide shows only what
       is next; a guide that overlaps two programmes still gets a
       "next" (four programmes are read per channel, not two).
    5. *The guide's stretch.* The route defaults to three hours from the
       half hour and caps a request at 36 hours. The page shows today
       from half an hour before now to midnight (three hours at least)
       and scrolls to now; a later day is midnight to midnight; days are
       the browser's own.
    6. *The grid carries no descriptions or icons.* A cell is a title
       and its times; the description and the icon load in the
       programme's detail, so a grid of hundreds of programmes fetches
       no icon.
    7. *Programme icons are cached on first sight,* not by the guide job:
       the first viewer to open a programme's detail has Parlour fetch
       its icon into `ARTWORK_DIR/livetv/icons/<16 hex>.<ext>` (LTV4's
       logo rules: http(s) only, JPEG/PNG/WebP/GIF by their bytes, 20
       MB). A failure is remembered for 6 hours (a `.miss` marker), so a
       dead host isn't asked on every view. An hourly prune removes
       copies no programme names any more, old markers and stale partial
       files. A guide channel's own icon isn't used: a channel's logo
       stays its stream's `tvg-logo`.
    8. *The live player is a page of its own,* `/watch/live/{id}`, not
       the item player with switches: none of the item player's
       machinery (resume, Skip, autoplay, still watching) is there to
       turn off. The browser's controls are off, since their seek bar
       covers whatever the browser holds; the page's bar covers only the
       live window, and every seek (keys, bar, or the browser itself) is
       held to it.
    9. *hls.js first.* The live player uses hls.js wherever Media Source
       exists, and the browser's own HLS only where it doesn't (the VOD
       player prefers native HLS). It holds playback two segments (8 s)
       behind the newest, so about 16 of the 24 seconds can be rewound.
       "LIVE" means no more than 12 s behind.
    10. *A channel switch happens in place* and replaces the history
        entry, so Back leaves the player rather than stepping back
        through channels, and full screen stays. Presses made while a
        channel's detail loads wait for it and step on from it, without
        starting the channels passed over.
    11. *Reports.* A start report once the channel plays, a progress
        report every 10 s (position 0) to keep the session in Now
        Playing, a stopped report on a switch or on leaving.
    12. *A stopped channel is asked for again once* (LTV6 reading 9 left
        the reconnect to the player): when the stream fails, a progress
        report goes first (so an admin's stop, which also cuts the
        stream, is shown and not undone); then playback-info is asked
        again, at most once a minute; after that the page says the
        channel stopped and offers "Try again".
    13. *The overlay* is up for 6 seconds when a tuned channel's picture
        starts; Info or I toggles it. Hidden while the page shows a
        refusal or an admin's stop.
    14. *Keys.* Page Up / Page Down and a remote's ChannelUp /
        ChannelDown change channel; ↑/↓ are left alone. ←/→ move 5 s (10
        with Shift) inside the window.
    15. *Refreshing.* The channel list reloads every minute, the guide
        every five, and the player's now/next when the programme on now
        ends.
    16. *The web's tests run under plain Node* (`node --test`, its type
        stripping; Node 22.18 or later), with no test framework added.
        Only DOM-free modules can be tested that way.
- [x] LTV8 (M) **Optional external inputs**, both off unless the admin
  adds them (D42).
  - **HDHomeRun.** Added by IP or host name, with no broadcast
    discovery (reading 7). It reads `discover.json` (`DeviceID`,
    `TunerCount`, `LineupURL`) and `lineup.json` (`GuideNumber`,
    `GuideName`, `URL`, `Tags` with `drm` / `favorite`). Streams come
    from the lineup's URLs (`:5004/auto/v<GuideNumber>`, MPEG-TS).
    Channels tagged `drm` are listed as unplayable. The guide comes
    from any XMLTV source the admin adds (reading 8).
  - **Dispatcharr.** A preset, not a client of its API. Dispatcharr
    publishes an M3U, an XMLTV guide and HDHomeRun emulation per
    channel profile. So "add Dispatcharr" asks for its M3U and EPG
    links and creates an `m3u` source and a guide source. Or the
    admin points the HDHomeRun input at Dispatcharr's HDHR link.

  Flow: `livetv_inputs_flow.rs` against fixture endpoints.

  *Done 2026-12-02:* `parlour_catalog::livetv_hdhomerun` (the address,
  `discover.json` and `lineup.json` read into LTV2's shape; pure but for
  two fetches), LTV3's refresh taught tuners (`livetv_refresh::
  refresh_tuner`), and `parlour_server::livetv_inputs` (the Dispatcharr
  preset). Each module comment is its rule-by-rule spec. Migration
  `20261212000000_ltv8_inputs.sql` adds `livetv_sources.device_id` and
  `livetv_streams.drm` / `favorite`. No new job kind, no new
  dependency; format v1 is unchanged (the three columns are on tables
  left out of the bundle). LTV4's refusal of `hdhomerun` and LTV3
  reading 12 (tuners not refreshed) are lifted.
  - **The routes** (admins only). `POST
    /api/v1/admin/livetv/libraries/{id}/sources` takes `"kind":
    "hdhomerun"` with an `address` (an IP address or host name, with a
    port if needed, or an http(s) base such as Dispatcharr's HDHR
    link): the tuner's `discover.json` is read at once (400 with a fixed
    sentence when nothing answers, or the answer isn't a tuner's),
    `TunerCount` is the source's `max_streams` and `DeviceID` its new
    `device_id`; `max_streams` can't be sent for a tuner (400). `PUT
    …/sources/{id}` reads a tuner's new address the same way, and
    refuses a changed `max_streams`. "Refresh now" and the schedule
    take tuners; the upload still refuses one (400). `POST
    /api/v1/admin/livetv/libraries/{id}/dispatcharr` `{"name"?,
    "m3u_address", "epg_address", "selection_mode", "user_agent"?}`
    makes an `m3u` source and a guide source in one transaction (201,
    with both and both first refresh jobs). The source DTO gains
    `device_id` and `drm_streams`, a stream `drm` and `favorite`, a
    channel's stream `drm`, the selection report `drm`.
  - **Playback.** LTV6's failover skips a `drm` stream; a channel whose
    only available streams are `drm` is LTV6's **422 `unplayable`**
    ("This channel is copy-protected (DRM) on its tuner…") before any
    run starts, so the tuner isn't asked. A tuner's lineup URL is what
    the runner opens, so a busy tuner (503 / 805) is LTV6's "all tuners
    in use".
  - **The pages.** `/admin/livetv`'s add form asks what the source is:
    an M3U playlist, an HDHomeRun tuner by its address (with the
    no-network-search, DRM and guide hint), or Dispatcharr (its M3U and
    EPG links; no schedule field). The list shows a tuner's DeviceID
    and tuner count and each source's copy-protected count. A tuner's
    page shows the same, its limit as text (not a field), no file
    upload, a "DRM · can't be played" badge (the box can't be ticked)
    and a "★ favourite" badge per stream, and "Tick the tuner's
    favourites". The channels page marks a DRM stream and a channel
    left with only DRM ones.
  - **Tests.** 6 unit tests in `livetv_hdhomerun` (addresses to bases,
    `discover.json` and what isn't one, the lineup over a fixture with
    tags, the old `DRM`/`Favorite` fields, numbers given as numbers and
    every skip reason, what isn't a lineup and an empty one, errors that
    quote nothing, a dead tuner), 1 in `live_runner` (DRM skipped and a
    DRM-only channel refused), 1 in `livetv_admin` (a tuner's address,
    its count as its limit, its DTO), 2 in `livetv_inputs` (the preset
    plans a playlist and a guide; both links, different ones, and a
    mode are needed, and no refusal quotes one), and the tuner count in
    the refresh sentence. Fixtures:
    `crates/catalog/tests/fixtures/livetv/hdhomerun-{discover,lineup}.json`.
    `livetv_inputs_flow.rs` runs against a local stub (`.example.test`
    for the dead hosts): nothing exists before the admin adds it; the
    add's refusals (no mode, a non-http scheme, a dead host, a page that
    isn't a tuner, a limit by hand) each making nothing; a tuner added
    with a credential in its address (kept as a base URL, shown by
    host); the first refresh (numbers, `drm`, `favorite`, nothing picked
    in `chosen` mode); a tick that leaves the DRM ones; a refresh with a
    new tuner count, a channel turned DRM (422 with the reason, the
    tuner not asked), a dropped and a new entry; a 304 still reading
    the count; a switch to `all` carrying no DRM stream; a busy tuner
    read as "all tuners in use" through the lineup's URL; a limit by
    hand and a dead new address refused; a 500 `discover.json`, an
    empty lineup and an HTML lineup each changing no stream, channel or
    pick; the upload refused; the schedule refreshing a tuner; an HDHR
    emulation at a path added by bare host and path; the preset (both
    links needed, a taken name a 409 with nothing made, then both
    sources, their refreshes, `tvg-id` links, and the tuner's channel
    matched to the guide by name); and no token, stub path or host in
    any response, job, Activity entry or `last_error`, and no
    `DeviceAuth` kept. `livetv_schema_flow.rs` pins the three new columns
    and their defaults; `livetv_channels_flow.rs`'s old "a tuner isn't
    built yet" check now reads as a refused tuner address.
  - **Checked in headless Chromium** (chrome-headless-shell 151)
    against a private instance and a local stub (a tuner whose lineup
    streams live H.264/AAC MPEG-TS from ffmpeg, Dispatcharr's M3U and
    XMLTV), all through the real jobs on the server's own workers: 43
    checks passed. Nothing exists before it is added; the add form's
    three kinds (labels, hints, fields and button change with the kind;
    Dispatcharr asks for both links and no schedule); a page that isn't
    a tuner refused on the form with nothing made; the tuner added by
    host and path, its DeviceID and tuner count on the notice and the
    list, the host only, the form cleared; the worker's first refresh;
    the copy-protected count; the tuner's page (header, no upload, the
    limit as text, two DRM and two favourite badges, DRM boxes that
    can't be ticked, "Tick the tuner's favourites (1)" leaving the DRM
    favourite out, the guide link); ticking the favourite and saving the
    settings; the channel numbered `5.1`; Dispatcharr added through the
    form (both sources, "credentials present", no token or path on the
    page, the guide on the guide page); its channel carried and the
    tuner's channel matched to the guide by name; the viewer's channel
    list with the tuner channel's programme; the tuner channel playing
    in the live player (real H.264 through hls.js, from the lineup's
    URL); no browser request to the stub or carrying the token; no
    console error after signing in but the refused add's 400. The
    server log held no error, no token and no stub path.
  - **Readings made in LTV8, for the owner's veto:**
    1. *A tuner is read when it is added.* The add (and a new address)
       reads `discover.json` at once (10 s, 64 KB), so a typo is said on
       the form and nothing is made; the lineup waits for the first
       refresh job, as a playlist does. The error is a fixed sentence
       ("the tuner didn't answer: could not connect", "doesn't answer
       as an HDHomeRun…").
    2. *The address.* An IP address or host name (with a port if
       needed) becomes `http://<it>/`; a full http(s) address is a base,
       `discover.json` on its end is dropped, and a query string is
       refused (no tuner or HDHR link has one). It is kept as that base
       URL and shown by host, as LTV4 reading 11 has it. A user name and
       password in it are sent to `discover.json` only.
    3. *`TunerCount` is the limit, and only the tuner sets it.* It is
       written to `max_streams` on add and on every refresh that reads
       `discover.json`, even one whose lineup then fails or is a 304. A
       count outside 1–64 isn't a tuner. The admin can't set a tuner's
       limit (400); the edit page shows it as text.
    4. *`LineupURL` is followed as the tuner gives it* (http(s) only),
       else `<base>lineup.json`. It may name another host.
    5. *The identity key is the guide number* (`guide-number:<n>`, a
       third form beside LTV1 reading 6's two), with the URL as LTV3's
       second match; an entry with no number keys on its name. The
       number is the stream's `tvg_chno`, so a channel is numbered
       `5.1` when that is free (LTV3 reading 5).
    6. *What a lineup entry gives.* The name is `GuideName`, else the
       number; there is no group, logo or `tvg-id` (a tuner gives none),
       so LTV5 matches a tuner's channel to a guide by its normalised
       name (`KHBR-HD` finds `KHBR`). `VideoCodec` / `AudioCodec` are
       not stored: LTV6 reads the codecs from ffmpeg (reading 9).
    7. *Tags.* `Tags` is read as SiliconDust's HTTP guide gives it, a
       comma-separated list, in any case and spacing; a list in JSON
       form and the older `DRM: 1` / `Favorite: 1` fields read the same.
       Other tags are ignored.
    8. *A `drm` channel is listed, never played or carried.* It is a
       stream row marked `drm`, shown on the tuner's page with its
       badge and counted on the list. It can't be ticked (counted as
       `drm` in the report), `all` mode doesn't carry it, and the
       `all`-mode untick guard doesn't count it. A stream that turns
       `drm` keeps the channels it is on (as an unavailable one does);
       failover passes over it, and a channel left with only `drm`
       streams answers 422 with the reason before any tuner is asked.
       Viewers' channel lists don't mark it: the player shows the 422's
       sentence, as for codecs (LTV7 reading 12's page).
    9. *Favourites tick nothing by themselves* (D42, reading 7). They
       are marked, and the tuner's page offers "Tick the tuner's
       favourites", which ticks the playable, uncarried ones by id.
    10. *Refresh.* A tuner rides LTV3's job, schedule (daily, 09:00
        UTC), failure count, notice and Activity as a playlist does. The
        job lists a failure as "the lineup wasn't refreshed: …"; an
        applied refresh's Activity sentence ends "; N tuners". A tuner
        that doesn't answer, a `discover.json` or lineup that isn't
        one, a lineup status other than 200 / 304, and an empty lineup
        ("run a channel scan on the tuner") are failures that change
        nothing. A lineup is capped at 8 MB and 30 s. An upload is still
        refused: a lineup comes from the tuner.
    11. *The Dispatcharr preset* is one call: one name for both sources
        (default "Dispatcharr"), refused with a 409 when either list
        already has it, so nothing half-made remains; both links are
        required and must differ; the selection mode must be chosen;
        the User-Agent goes on both; LTV4's and LTV5's defaults
        otherwise (09:00 and 09:30 UTC, guide priority 0). Afterwards
        they are ordinary sources edited and removed one by one;
        nothing but Activity's `"preset": "dispatcharr"` detail
        remembers the preset. Parlour never calls Dispatcharr's API.
    12. *Activity.* Adding a tuner writes `livetv.source_added` (no new
        kind) whose sentence says "tuner" and names its DeviceID and
        count; the preset writes `livetv.source_added` and
        `livetv.guide_source_added`, one per source made.
    13. *`DeviceID` is kept and shown* (a new column); `DeviceAuth`
        (rotating, reading 8) is never read or kept, so SiliconDust's
        cloud guide stays out of the first build.
- [x] LTV9 (S) **`docs/LIVE-TV.md`**: the admin guide and the API
  contract, written when LTV6 lands.

  *Done 2026-12-02:* a docs task, written from the code on `main` at
  69c9cf6 (LTV1–LTV8 merged). No code, no route, no migration, no job
  kind, no dependency and no test changed, and format v1 is unchanged.
  - **The document.** `docs/LIVE-TV.md` has two parts.
    - **Part 1, the admin guide (§1–§10)** starts with the "Done when"
      as steps (§1), then covers:
      - the library and its grants;
      - M3U sources, HDHomeRun tuners and the Dispatcharr preset;
      - `all` / `chosen`, ticking and filters;
      - numbers, editing, merging, failover and logos;
      - the XMLTV guide, suggestions and matching;
      - refresh, uploads and the notices at 3 and 24;
      - what a viewer with a grant sees, and how a channel plays (D44's
        runner);
      - a table of what can go wrong, with what the viewer and the
        admin each see.
    - **Part 2, the API contract (§11–§20)** covers conventions and
      auth, then every route LTV3–LTV8 built: 15 admin source and
      channel routes, 12 guide routes, the preset, 5 viewer routes, the
      logo route, playback-info and the HLS. Also the playback reports,
      Now Playing and the admin stop for live sessions; the two job
      kinds with their payloads and results; the 15 Activity kinds and
      their sentences; the two notices; the refusal sentences by
      status; and what isn't there.
  - **How it was checked.** Every route, field, status and sentence was
    read from `crates/server/src/livetv*.rs`, `live_runner.rs`,
    `playback.rs`, `notices.rs`, `crates/catalog/src/livetv_*.rs`,
    `crates/playback/src/lib.rs` and the web pages on this branch.
    - A script compared every backticked sentence in the document with
      the source. Those not found verbatim are each built by a
      `format!` from a constant or a placeholder, and each was checked
      by hand.
    - The internal anchors and `§` references resolve.
    - The examples are shapes taken from the response structs, with
      `.example.test` hosts and shortened ids. Unlike CL6's, they
      were **not run** against an instance: no behaviour changed, so
      LTV7's and LTV8's browser checks stand as the running evidence.
  - **Pointers.** `docs/ARCHITECTURE.md` §7 and §11, `docs/ROADMAP.md`
    Phase 13, and this file's header now name `docs/LIVE-TV.md`.
  - **Routes not found.** Each of these was looked for and doesn't
    exist, so the contract doesn't list it:
    - an admin `GET` or `DELETE` for one channel (the library's list
      and bulk `remove` cover them);
    - any Live TV route open to a device token (LTV6 reading 11);
    - a route that reads a tuner's `discover.json` without a refresh.
  - **Discrepancies found, for the review/fix loop** (behaviour left as
    built, per the step's rule; the document states what the code does).
    *All four fixed in the review/fix loop, 2026-12-02; each item says
    how, and `docs/LIVE-TV.md` states the fixed behaviour.*
    1. *The tuner upload's 400 reads badly.* `crates/server/src/
       livetv.rs:537–539` wraps every refusal as `"That file can't be
       used: {why}."`. For a tuner the reason is already a whole
       sentence (`crates/catalog/src/livetv_refresh.rs:758–760`, "Only
       an M3U source takes a playlist file."), so the client gets
       "That file can't be used: Only an M3U source takes a playlist
       file.." (a capital mid-sentence and two full stops). No test
       checks this message. **Fixed 2026-12-02:** the reason is
       lowercase with no full stop of its own (`livetv_refresh.rs`), so
       the 400 reads "That file can't be used: only an M3U source takes
       a playlist file."; `livetv_inputs_flow.rs` checks the sentence.
    2. *Every untick on an `all` source is refused, with the tick
       sentence.* `crates/server/src/livetv_admin.rs:1065–1070` refuses
       any `selection` action but `preview` on an `all` source, with
       "…switch it to "chosen" to tick channels." LTV4 reading 2 says an
       untick is refused only when it "would leave an available stream
       of an `all` source on no channel" (the `ALL_MODE_REFUSAL`
       sentence, which `put_channel_streams` and bulk `remove` use).
       So an untick of a stream an `all` source could spare (an
       unavailable one, or one also on another channel) is refused, and
       the sentence names the wrong action. The page hides the controls
       in `all` mode, so only the API meets it. **Fixed 2026-12-02:**
       on an `all` source only a tick gets the tick sentence; an untick
       is refused with `ALL_MODE_REFUSAL` only when
       `uncarried_all_streams` finds it would leave an available stream
       on no channel, and goes through otherwise
       (`livetv_admin.rs` `selection`; `livetv_channels_flow.rs`).
    3. *Two routes answer a malformed id differently.*
       `crates/server/src/livetv_play.rs:175` and `:292` type the path
       as `Uuid`, so playback-info and the HLS answer a malformed
       channel id with the framework's plain-text 400. Every other Live
       TV route answers JSON 404 `no such …`. **Fixed 2026-12-02:**
       both take the id as text and answer a malformed one JSON 404
       `no such channel` (`livetv_play.rs` `channel_id_from_path`;
       `livetv_viewer_flow.rs`).
    4. *An admin channel's `available` counts DRM streams.*
       `crates/server/src/livetv_admin.rs:1260` is `bool_or(t.available)`
       over every stream. A channel whose only available streams are
       `drm` reads `available: true` in `GET …/libraries/{id}/channels`,
       yet playback refuses it (422). The admin page marks such a
       channel from its streams' `drm` (LTV8), so only API readers are
       misled. This matches LTV3 reading 2's wording, which predates
       DRM. **Fixed 2026-12-02:** the
       count is `bool_or(t.available AND NOT t.drm)`, so it counts only
       playable streams (`livetv_admin.rs` `load_channels`;
       `livetv_inputs_flow.rs` checks a DRM-only channel reads `false`).
  - **Readings made in LTV9, for the owner's veto:**
    1. *One document, two parts.* The guide and the contract share
       `docs/LIVE-TV.md`, as the step names one file. API-AUDIO's
       contract is a document of its own because native apps read it;
       Live TV has no native routes yet.
    2. *The design record stays in TODO.md.* The document cites
       modules and readings rather than repeating every rule. Its
       readings and discrepancies are here, not in the document.
    3. *No stability promise.* Unlike API-AUDIO §1's "contract version
       1", the document makes none. Every Live TV route is
       web-session-only, and the only client is Parlour's own web UI. A
       promise is proposed for when native Live TV routes come.
    4. *The code wins.* Where the code and a reading differ, the
       document states the code and quotes the sentence as sent, the
       broken one included (§19). The discrepancies above are listed
       for the review/fix loop, not fixed here.
    5. *Sentences are quoted with placeholders.* Activity and notice
       sentences show `{source}`, `{library}`, `{n}` and so on, with
       one filled example each, rather than every variant.
    6. *The decisions are quoted, not paraphrased.* D42, D43 and D44
       appear in their own words at the top; the discussion that led to
       them stays in DECISIONS.md and TODO's Phase 13 readings.
    7. *Labels as built.* The guide uses the pages' own labels ("Edit
       channels", "Guide (XMLTV)", "Tick all in group", "Match again",
       "Link…", "No guide", "Automatic"), so it reads against the
       screen.
    8. *Hosts only in examples.* Every example address is under
       `.example.test`, credentials are shown only as
       `"credentials": true`, and tokens as `…`. The web's own tuner
       placeholder (a private IP address) is not repeated.
- [x] LTV10 (L) **Internet radio: FM stations as audio-only live
  sources.** *Spec written 2026-12-02 by the LTV10 run, before any
  code, from LTV1–LTV9 as built (the Done notes and readings above),
  D42/D43/D44 and the code on `main` at ffc681e.* What the owner's
  kickoff gave: stations by URL (Icecast/Shoutcast MP3 and AAC
  streams, and HLS audio `.m3u8`) and via M3U playlists of stations;
  a search of radio-browser.info; favourites; now playing from ICY
  `StreamTitle`; playback through D44's runner, with no video. Not
  given, so not built: a guide or EPG, recording (D42 (e)), an OTA
  tuner or SDR, publishing Parlour's own M3U (reading 11), format v2,
  iOS code and a deploy.
  - **Where radio lives: a library kind of its own, `radio`, on
    LTV1's tables.** A station is a `livetv_channels` row in a radio
    library. Its stream or streams are `livetv_streams` rows of one of
    the library's sources. It is reached by the normal grants
    (reading 3) and managed by admins only. This is neither a flag on
    TV channels nor a set of new station tables:
    - A station never appears in TV's channel list, guide or channel
      up/down. Those select `livetv` libraries only
      (`livetv_viewer.rs:252`), and the guide routes refuse any other
      kind (`livetv_guide.rs:422`).
    - Grants give a profile radio without TV, or the other way round.
    - LTV4 keeps a channel and its streams in one library, so a
      channel can't fail over from a TV stream to a station.
    - LTV3's refresh, LTV4's ticking, editing, numbering, failover
      and logos, and LTV6's limits, runner and sessions all apply as
      built.

    `radio` takes `livetv`'s LTV1 rules: no folders, the kind is
    fixed, and the scanner skips it. It joins format v1's library
    kinds as `livetv` did (LTV1 reading 1), so the library, its name
    and its grants travel and nothing from its tables does.
  - **Sources in a radio library.**
    - **`m3u`**: an M3U playlist of stations. LTV2's parse and LTV3's
      refresh apply as built: D43's schedule, "refresh now", the
      upload, `all` / `chosen`. The identity key is LTV2's:
      `tvg-id:<id>`, else `name:<group>` LF `<name>`, with the URL as
      the second match.
    - **`stations`** (a new kind): the station list the admin keeps by
      hand. There is one per radio library, made by the first station
      added and named "Stations"; the admin may rename it. It has **no
      address**, so the migration lets `address` be NULL for this kind
      only (LTV1 reading 11 foresaw this). It is never fetched: the
      schedule skips it, and "refresh now" and the upload answer 400.
      It carries every station it holds (`all`).
      - **Identity key (D43 (b)).** A station added from
        radio-browser is keyed `radio-browser:<stationuuid>`. One added
        by address takes D43 (b)'s name form, `name:` LF `<name>` (no
        group).
      - **Duplicates.** The list is never refreshed, so the key only
        stops a station being added twice: the same `stationuuid`, or
        the same URL, is a 409.
      - **Removing a station** removes its stream, and any channel
        left with no stream (LTV4 reading 8).
    - `hdhomerun` and the Dispatcharr preset are refused in a radio
      library (400). `stations` is refused in a Live TV library.
  - **Adding a station by address.**
    `POST /api/v1/admin/livetv/libraries/{id}/stations`
    `{"name", "url", "group"?}` adds a station.
    - **The URL check.** It must be http(s) (LTV2's rule). It is read
      once, at once (10 s, the first bytes, then closed), so a typo is
      said on the form, as LTV8 reading 1 does for tuners.
    - **What is taken.** A 2xx answer that is a stream (an
      Icecast/Shoutcast MP3 or AAC body, or anything that isn't text),
      or an HLS playlist.
    - **What is refused**, each with a fixed sentence that never quotes
      the address: no answer, an error status, an HTML page, and a
      station playlist file (`.pls`, or an M3U that isn't HLS). The
      playlist sentence says to give the stream's own address, or to
      add an M3U as a playlist source.
  - **radio-browser.info** (its public API, read firsthand for
    behaviour only).
    - **Search.** `POST /api/v1/admin/livetv/libraries/{id}/stations/search`
      `{"query", "country"?, "tag"?}` searches radio-browser's
      `/json/stations/search` from the server. It sends the name
      (contains), `countrycode` and `tag`, with `hidebroken=true`,
      ordered by `clickcount` descending, 25 results. It sends a
      User-Agent naming the app (`Parlour/<version>`), as the docs ask.
      The query is checked as POD7's is.
    - **Finding a server.** The docs ask clients to find servers
      through DNS (`all.api.radio-browser.info` with reverse lookups,
      or the SRV record), to try the next server on a failure, and
      never to hard-code one. Parlour has no reverse or SRV resolver.
      So it reads `/json/servers`, which the docs offer to clients that
      can't do those lookups, through `all.api.radio-browser.info`.
      It keeps that list for an hour and tries up to three servers in
      random order. `PARLOUR_RADIO_BROWSER_BASE` pins one base; tests
      point it at a stub.
    - **A result** is `{stationuuid, name, host, codec, bitrate, hls,
      countrycode, language, tags, votes, clickcount, last_check_ok,
      playable, added}`. It never carries the stream's or the
      favicon's address, only the stream's host: reading 5's rule is
      kept uniform, though the directory's addresses are public.
      `playable` means the web player can play the station: AAC, MP3
      or HLS.
    - **Adding a result.** `POST …/stations` `{"stationuuid"}` adds a
      result. The server reads `/json/stations/byuuid/{uuid}`, so the
      address never passes through the page (as LTV5 reading 12 does
      for guide suggestions). It takes `url_resolved` (else `url`),
      the name, the first tag as the group, and the favicon as the
      stream's `tvg-logo`. The logo is cached LTV4's way.
    - **Clicks.** The docs ask clients to call `/json/url/{stationuuid}`
      every time a user starts playing a stream. Parlour does so, without
      waiting for the answer, each time playback-info hands a profile a
      station added from the directory. The request comes from the
      server and says nothing about the viewer.
  - **Favourites are each profile's own.** A new table,
    `radio_favourites` (profile, station, when), holds them.
    - **Why not the admin's.** The admin's curation is already what
      the library carries: ticking, hiding and numbering. A ★ is a
      listener's own list, as a podcast subscription is.
    - **Reading 11 stands for TV.** It called per-profile *channel*
      favourites "not asked for", and that stays true: the routes take
      a radio station only, and a TV channel's id is a 404. LTV8's
      tuner `favorite` tag is a different thing: it is the tuner's
      list, offered for ticking.
    - **Routes.** `PUT` and `DELETE /api/v1/radio/stations/{id}/favourite`
      (204) follow LTV6's access rule.
    - **Lifetime.** A favourite of a station the profile can no longer
      see is kept but not listed. It goes when the station or the
      profile goes (a cascade).
    - **Bundle.** It is left out of v1 and proposed for v2 with
      `livetv_channels`, since it names a channel v1 doesn't carry
      (reading 12, `coverage.rs`, `IMPORT-EXPORT.md` §17).
  - **Now playing, from ICY.** The runner asks a radio station's stream
    for ICY metadata (`Icy-MetaData: 1`). TV streams aren't asked, so
    they are untouched.
    - **Reading the title.** When the answer names an `icy-metaint`,
      Parlour takes the metadata blocks out of the body before ffmpeg
      reads it. It keeps the latest `StreamTitle` on the run, with the
      time it changed.
    - **Where it lives.** Only in memory. It is never logged or stored,
      and never put in Activity.
    - **The text.** UTF-8, else Latin-1; trimmed; at most 256
      characters. An empty title is none.
    - **No title** comes from an HLS station or a stream without ICY.
    - **Where it is shown.** As `now_playing` on the station list, and
      at `GET /api/v1/radio/stations/{id}/now-playing`
      (`{title, since}`, both null when there is nothing).
  - **Playback is LTV6's, unchanged at the routes.** That covers
    playback-info, the HLS under the channel token, the reports with
    `channel_id`, Now Playing, the admin stop, the limits and
    failover.
    - **The runner as built carries an audio-only channel.** Its
      `-map 0:v:0?` is optional, and `live_refusal` passes a missing
      video stream (`crates/playback/src/lib.rs:325`, with a test at
      `:514`).
    - **Two minimal extensions.** The ICY demux above. And a station's
      run maps only the first audio stream (`-vn`), because an MP3
      stream's ID3 cover art reaches ffmpeg as a video stream.
    - **Codecs** follow the rule as built. The web player gets AAC and
      MP3. Opus, Vorbis and FLAC get LTV6's 422 with the reason.
      playback-info gives a station `video: null`.
  - **The web.**
    - **Admin.**
      - Server → Library's kind list gains "Radio".
      - Server → Live TV's library pickers list radio libraries too,
        marked "(radio)". The guide page's picker keeps Live TV
        libraries only.
      - For a radio library, the add-source form offers only "An M3U
        playlist of stations".
      - A new page, `/admin/livetv/radio` ("Radio stations"), adds a
        station by address, and finds one on radio-browser. A result
        shows its host, codec, bitrate, country and tags, with "Add",
        or "Added" once it is in the list, and "the web player can't
        play this" when it isn't `playable`. The page lists the
        stations with Remove.
      - Renaming, numbering, hiding and failover use LTV4's channels
        page, whose picker includes radio libraries.
    - **Viewer.**
      - The sidebar gets a **Radio** section, with one "Stations" entry
        per radio library (LTV7 reading 2's pattern).
        `/library/{id}` of a radio library opens it.
      - `/radio?library=` lists Favourites first, then every station.
        Each shows its logo, name, group, what is playing now (while
        it is on) and a ★ toggle. There is a group filter when there
        are groups.
      - A station plays on the page itself, since there is no picture
        and so no player page. A player bar shows the logo, the name,
        what is playing now (refreshed every 10 s), play/stop, mute
        and volume.
      - Playback uses an `<audio>` element with hls.js first (LTV7
        reading 9), and LTV7's reports: start once it plays, progress
        every 10 s, stopped on a switch or on leaving.
      - A refused station shows the server's reason. A failed stream
        is asked for again once (LTV7 reading 12), then offers "Try
        again".
  - **Not in LTV10:**
    - a guide or EPG for radio;
    - recording, DVR or timeshift;
    - an OTA tuner or SDR;
    - publishing an M3U;
    - format v2;
    - iOS code;
    - a deploy;
    - parsing `.pls` files;
    - HLS ID3 timed metadata;
    - Shoutcast v1's `ICY 200 OK` status line (not HTTP);
    - radio-browser votes.

  Flow: `radio_flow.rs`, against a local stub. The stub serves the
  radio-browser API, an Icecast-like MP3 stream with ICY metadata
  (made by ffmpeg), an M3U of stations, an Opus station, an HTML page
  and a PLS file.

  **Done when:** the admin makes a Radio library and grants it, adds a
  station by its address and another from a radio-browser search (or
  an M3U of stations), and a profile with the grant opens Radio, stars
  a station and listens to it in the web player. The page shows what
  is playing from the stream's ICY title. Nothing is recorded, and the
  station never appears among the TV channels or in the guide.

  *Done 2026-12-02:* built to the spec above.
  - **Modules.** `parlour_catalog::radio` (ICY, the address check,
    radio-browser.info) and `parlour_server::radio` (the routes). Each
    module comment is its rule-by-rule spec.
  - **The runner.** `live_runner` has a "Radio (LTV10)" part: the ICY
    demux in its feeder, `-map 0:a:0 -vn`, and the run's
    `now_playing`.
  - **Migration.** `20261213000000_ltv10_radio.sql` adds:
    - `radio` to the `libraries.kind` CHECK;
    - `stations` to the `livetv_sources.kind` CHECK;
    - `address` made nullable, with CHECK `(kind = 'stations') =
      (address IS NULL)`;
    - the `radio_favourites` table.
  - **Unchanged:** no new job kind, no new dependency, and format v1's
    shape. `radio` is a new value in its library kinds (reading 1).
  - **The routes.** Admins only:
    - `GET` and `POST /api/v1/admin/livetv/libraries/{id}/stations`;
    - `POST …/stations/search`;
    - `DELETE /api/v1/admin/livetv/stations/{id}`.

    Viewers (LTV6's access rule):
    - `GET /api/v1/radio/stations?library=`;
    - `GET /api/v1/radio/stations/{id}/now-playing`;
    - `PUT` and `DELETE /api/v1/radio/stations/{id}/favourite`.

    LTV4's source routes take a radio library, and refuse a tuner and
    the Dispatcharr preset there. Playback is LTV6's routes, unchanged.
  - **Config.** `PARLOUR_RADIO_BROWSER_BASE` pins radio-browser's
    base.
  - **Web.**
    - Server → Library's kinds gain "Radio (no folders)".
    - Server → Live TV lists radio libraries, marked "(radio)", with
      "Radio stations" and "Edit stations". Their add form offers only
      "An M3U playlist of stations".
    - A new page, `/admin/livetv/radio`, has add by address, the
      radio-browser search, and the station list.
    - The sidebar gets a **Radio** section, and `/library/{id}` of a
      radio library opens `/radio`.
    - `/radio` has Favourites, All stations, a group filter, and a
      player bar (`<audio>`, hls.js).
    - The page's rules are in `$lib/radio.ts`, tested by
      `web/tests/radio.test.mjs` (added to `npm test`).
  - **Docs.**
    - `docs/LIVE-TV.md` gets Part 3 (§21 the admin guide, §22 the
      contract). §20's stale "No radio" line is rewritten, and §12 and
      §19 have the new library sentence.
    - `docs/IMPORT-EXPORT.md` §17.3 covers radio.
    - `coverage.rs` adds `radio_favourites` (proposed for v2).
    - ARCHITECTURE §7 and §11, and ROADMAP Phase 13, are updated.
  - **Tests.**
    - **Unit, `parlour_catalog::radio` (6):**
      - ICY blocks taken out of pieces of any size, from 1 byte to
        the whole body;
      - unusable `icy-metaint` values;
      - titles: Latin-1, UTF-8, an apostrophe, no closing `;`,
        control characters, empty, the cap;
      - a station's answer told by its type and first bytes (MP3,
        AAC, Ogg, HLS, an M3U and a bare URL list, PLS, HTML, empty),
        with no address in any refusal;
      - the radio-browser fixture
        (`crates/catalog/tests/fixtures/radio/stations.json`):
        `url_resolved` over `url`, dropped non-http addresses,
        skipped entries, `playable`, `Debug` hiding addresses;
      - server lists, the query, country, tag and uuid checks.
    - **Unit, elsewhere:**
      - 3 in `parlour_server::radio`: hosts only in a station and in
        a search result; groups.
      - The runner's command test covers the audio-only map.
      - `libraries` covers the `radio` kind's rules.
    - **`radio_flow.rs`** runs the real ffmpeg against a local stub,
      with `.example.test` for the dead host. It covers:
      - the kind's rules;
      - a tuner, the preset and a hand-made `stations` source each
        refused;
      - stations refused in a Live TV library, and the guide's
        routes refusing a radio library;
      - five bad addresses, each refused with its sentence and making
        nothing;
      - a station added by address, shown by host, and a duplicate
        409;
      - the station list: no address, no refresh, no upload, three
        refused edits, and a rename;
      - the search: refused queries sending nothing, and Parlour's
        User-Agent with the documented parameters;
      - an add by uuid: a bad one, an unknown one, then once (409 the
        second time), "Added" in the search, and the icon cached by
        the logos pass;
      - an M3U of stations refreshed into the radio library, beside a
        TV library;
      - viewers: no grant, then the list in order with a cached logo,
        and TV's list and guide without stations;
      - favourites per profile (idempotent, not the admin's), and a TV
        channel, a hidden station and a malformed id each a 404;
      - the ICY station: audio-only HLS, ICY asked for, no
        `StreamTitle=` in a segment, the first and then the second
        (UTF-8) title, and the session in Now Playing;
      - the cover-art MP3 playing with `video: null`, ICY asked for,
        no title, and the click counted at radio-browser;
      - the M3U's AAC station playing, and the Opus station 422 "sound
        is OPUS";
      - the TV stream never asked for ICY;
      - removal taking the favourite, and a playlist's station a 404
        on the station route;
      - three `station_added` and one `station_removed` Activity
        entries;
      - no token, stream path or dead host in any answer, Activity
        entry or log line, and no title in the log.
    - `bundle_schema_flow` holds the new table's fate and the widened
      kind CHECK.
    - `livetv_schema_flow` changes in three ways:
      - it pins `address` as nullable;
      - its unknown-kind example is now `comics` (`radio` is a kind),
        with the longer kind message;
      - it checks the new CHECK: an `m3u` or `hdhomerun` source with no
        address, and a `stations` source with one, are each refused.
  - **Checked in headless Chromium** (chrome-headless-shell 151, 26
    checks passed). The setup:
    - a private instance (its own database, `PARLOUR_RADIO_BROWSER_BASE`
      at a local stub, the real refresh worker);
    - a Python stub serving a looping MP3 station with ICY titles, and
      radio-browser's API.

    What was checked:
    - **The admin page:** the station by host only; a search through
      the form showing host, codec, bitrate, country and tags; Add
      turning into "Added" with the list growing and the station
      marked as from radio-browser.info; a 404 address refused on the
      form with no address in the sentence.
    - **The listener:** the sidebar's Radio → Stations; the stations
      in order; the directory station's logo served from Parlour's
      cache.
    - **Playback:** the station playing in an `<audio>` element through
      hls.js (MP3 in TS), with time advancing and no `<video>` on the
      page; the bar showing the ICY title, then the next one with its
      `é` intact; the list's `now_playing`; a star moving the station
      under Favourites; the session in Now Playing; pause and stop.
    - **Hygiene:** no browser request to the stub or carrying the
      token; no console error. The server log held no error, token,
      stream path or title.
  - **Discrepancies found, for the review/fix loop** (behaviour left as
    built). *Both fixed in the review/fix loop, 2026-12-02.*
    1. *Server → Library can't make a Live TV library.* The kind list
       in `web/src/routes/admin/library/+page.svelte:432–441` has no
       "Live TV" option. It does have "Mixed", which the server refuses
       ("kind must be movies, …", `libraries.rs:233`). Yet LTV9's
       `docs/LIVE-TV.md` §1 step 1 says "add a library of kind Live
       TV", and the Live TV page's empty state says the same. LTV10
       added "Radio" only. A Live TV library can be made today only
       through the API. **Fixed 2026-12-02:** the form's kinds come
       from `web/src/lib/libraryKinds.ts`, exactly the server's
       `LIBRARY_KINDS` in order ("Mixed" gone, "Live TV (no folders)"
       offered); `web/tests/libraryKinds.test.mjs` holds the two lists
       together.
    2. *Now Playing calls a station "live TV".*
       `web/src/lib/NowPlaying.svelte:240` shows "Watching · live TV"
       for every `livetv_channel` session, a radio station's included.
       The session registry doesn't know a channel's library kind, so
       LTV10 left the card alone. **Fixed 2026-12-02:** a live
       session carries its channel's `library_kind`, and the card uses
       `liveSessionLine(kind)` (`web/src/lib/radio.ts`): "Listening ·
       radio" for a station, "Watching · live TV" otherwise
       (`web/tests/radio.test.mjs`, `radio_flow.rs`).
  - **Readings made in LTV10, for the owner's veto:**
    1. *Radio is a library kind of its own* (`radio`), not a flag on TV
       channels, and not new tables. The spec gives the reasons.
       Like `livetv` (LTV1 reading 1), it joins format v1's closed set
       of library kinds without a version bump. This is the reading
       most open to veto: the alternative is a `radio` flag on sources
       inside a Live TV library, which changes no format but mixes
       stations into TV's lists unless every list filters them.
    2. *The station list is made by the first add.* It is a
       `stations` source, one per library, named "Stations" (or the
       next free "Stations N"). It holds only what the admin added, so
       nothing is enabled by itself. Its address is NULL, enforced by
       a CHECK tied to the kind. Every query that reads an address
       reads `COALESCE(address, '')`, which shows no host. The source
       routes refuse to add one by hand.
    3. *The identity key, and duplicates.* A station from the directory
       is keyed `radio-browser:<uuid>`, else `name:` LF `<name>`. Only
       the station list is checked for duplicates, by uuid or by URL.
       So the same stream may be in the list and in a playlist, as
       Live TV's sources may share streams.
    4. *An address is read once when added.* That takes 10 s at most,
       and a few kilobytes read over 3 s. Playlist files are refused,
       not followed: radio-browser's `url_resolved` already follows
       them for directory stations. Directory stations aren't read on
       add, since the directory checks them daily and the search hides
       broken ones. *(They are since D181, 2026-12-28.)*
    5. *Finding radio-browser's servers.* Parlour uses `/json/servers`
       through `all.api.radio-browser.info`, keeps the list for an
       hour, and tries three servers at random. The docs prefer DNS
       reverse lookups or SRV records, which Parlour can't do without
       a new dependency.
    6. *Clicks are sent.* Each playback-info that hands a profile a
       directory station counts a click, as radio-browser's docs ask.
       It is sent from the server without waiting for the answer, and
       radio-browser counts one per IP per day. That tells
       radio-browser the server's address and what it plays, and
       nothing about the viewer. Leaving clicks out is the
       alternative.
    7. *Search results carry no icon*, only `has_logo` once added, so
       pages never load a third party's address (Phase 13 reading 6).
       `playable` is the directory's codec (AAC, AAC+, MP3) or HLS. It
       is a hint: the runner reads the real codecs.
    8. *Favourites are each profile's own, and for stations only.*
       They have their own table, so Phase 13 reading 11 stands for
       TV. A star on a station the profile can no longer see is kept
       and not listed. It goes with the station or the profile. A star
       writes no Activity, as LTV4's channel edits don't.
    9. *Now playing lives on the run.* It exists only while someone
       listens and the stream sends ICY. It isn't stored, so the list
       shows a title only for a station that is playing. The same
       title again keeps its `since`, and an empty one clears it.
       HLS ID3 titles aren't read.
    10. *Audio only means `-map 0:a:0 -vn`*, with no `?`. A station
        whose stream has no sound fails to start and fails over. The
        input's video facts are cleared, so cover art never trips the
        codec rule. The codec refusal still says "This channel's
        sound is …", since `live_refusal` is shared and unchanged.
    11. *A station plays on its list page*, in a player bar. It has no
        `/watch/live` page and no player that lasts across pages:
        leaving `/radio` stops it, as leaving the live player stops a
        channel. Channel up/down, the window bar and the overlay are
        TV's only.
    12. *The admin's pages are under Server → Live TV.* Radio
        libraries share its source list. Radio stations is a page
        beneath it, and Edit stations is LTV4's channels page. That
        page has no library picker: it is reached by link with
        `?library=`, so the spec's "whose picker includes radio
        libraries" reads as "which takes radio libraries".
    13. *One sentence changed.* LTV4's 400 for a library of another
        kind now reads `Only a Live TV or radio library has
        channels.`. Two Activity kinds are new: `livetv.station_added`
        and `livetv.station_removed`, in category `livetv`.
- **Done when:** the admin adds a playlist and picks channels (or
  carries them all), and adds a guide that matches them. A profile
  with a grant opens the guide, picks a channel and watches it live in
  the web player. Nothing is recorded, and nothing was set up that the
  admin didn't add.

### Readings

1. **DECIDED 2026-12-01 as D43: playlist and guide refresh.** How
   often a source and its guide are re-fetched, and what a refresh
   does. *The answer:* (a)(i) a per-source cron on the tick plus
   "refresh now", daily by default for guides and playlists;
   (b)(iv); (c)(ii); (d)(ii), with no auto-delete; (e)(i). See
   `docs/DECISIONS.md` D43. The question as put follows.

   *How Parlour does this today.* Podcasts: a per-show cron schedule,
   hourly by default, a once-a-minute tick, a conditional GET, a notice
   at 3 failures and the schedule off at 24 (POD2/D32). Files: a
   watcher, plus a nightly full scan on the 15-minute tick. Rows are
   never deleted, and missing-marking only happens after a clean walk
   (C8). Dispatcharr refreshes each account and guide source on its own
   interval or cron. It keeps a removed stream for N days of "stale
   retention" (0 = at once), and tells entries apart by a chosen hash
   key (name, URL, `tvg-id`…). SiliconDust asks guide clients to
   refresh every 20–28 hours, at random.

   *The parts to answer:*
   - **(a) Cadence.**
     - Options: (i) a per-source cron, as podcasts have it, with a
       default; (ii) one server-wide interval; (iii) manual only.
       There could be separate defaults for playlists and guides.
     - Trade-off: a playlist is small and changes rarely. An XMLTV
       file can be hundreds of MB, and providers rate-limit.
     - *The repo points to the shape:* (i), on the existing tick, plus
       a "refresh now". It does **not** settle the default numbers;
       daily for both is common, but that is the owner's call.
   - **(b) What makes an entry "the same" across refreshes.**
     - Options: (i) `tvg-id`; (ii) the URL; (iii) the name within its
       group; (iv) two keys, as POD2 matches an episode by guid **or**
       enclosure URL.
     - Trade-off: keyed on the URL, a provider rotating its URLs looks
       like every channel removed and re-added, which loses picks,
       numbers and guide links. Keyed on the name, a rename looks the
       same way.
     - *The repo points to* (iv): `tvg-id` when present, else the name
       within its group, with the URL as the second match.
   - **(c) New entries.**
     - Options: (i) always arrive unpicked, for the admin to pick; (ii)
       follow the source's mode (`all` carries them, `chosen` lists
       them as new and unpicked); (iii) auto-include per group, as
       Dispatcharr's "auto channel sync" does.
     - *Recommended:* (ii), because selection is optional in the
       owner's own words ("channel selection if i want as optional").
   - **(d) Removed entries.**
     - Options: (i) delete at once; (ii) mark unavailable and keep the
       channel's number, name, guide link and pick, and bring it back
       if it returns; (iii) as (ii), then delete after N days.
     - In every option, a failed or empty fetch removes nothing.
     - *The repo points to* (ii): C8 never deletes, and POD3 keeps
       rows. Whether (iii)'s clean-up is wanted is open.
   - **(e) A channel's URL changes while someone is watching.**
     - Options: (i) leave the running viewer alone, and use the new
       URL from the next start or reconnect; (ii) cut the viewer over
       at once.
     - Under a direct path (D44 (a)) only (i) is possible: the client
       holds the old URL.
     - *Recommended:* (i). A refresh should never interrupt a viewer.

2. **DECIDED 2026-12-01 as D44: the live-stream playback path.**
   *The answer:* (c), a server-side proxied remux serving clients
   HLS. The first build has no direct path, and (d) is not taken up.
   See `docs/DECISIONS.md` D44. The question as put follows.

   *What a channel's URL can be.* HLS (`.m3u8`, over http or https).
   MPEG-TS over HTTP, which is common for IPTV and is the only form an
   HDHomeRun serves. Rarely `udp://` or `rtmp://`. Provider URLs often
   carry the account's user name and password in the path or query.

   *What Parlour can do today.* Direct play and the VOD-only remux
   (see Grounding). No live runner. No transcode.

   *What the web player can play.* HLS (native or hls.js) or a plain
   file. It is served over `https://parlour.7gram.xyz`. Browsers block
   `http://` media on an https page (mixed content). hls.js fetches by
   XHR, so a direct HLS URL also needs the provider's CORS headers.
   MPEG-TS over HTTP plays in neither path without a new player
   library.

   *Options:*
   - **(a) Direct.** The client gets the channel's own URL, or a
     redirect to it as D32 (amended) does for undownloaded episodes.
     - For: no server CPU or bandwidth, and the least code.
     - Against, in the web player: an `http://` channel won't play
       (mixed content); HLS without CORS won't play; MPEG-TS won't
       play.
     - Against, anywhere: an HDHomeRun is a LAN address, unreachable
       away from home. The provider's credentials go to every viewer.
       There is no connection limit or upstream sharing. The admin
       stop can't cut a stream the client already holds.
   - **(b) Proxied relay.** Parlour fetches the stream and re-serves
     the bytes unchanged, rewriting HLS playlists to its own segment
     URLs.
     - For: mixed content, CORS, credentials, limits, sharing and the
       admin stop are all solved.
     - Against: raw MPEG-TS still won't play in the web player.
   - **(c) Proxied remux.** `ffmpeg -c copy` from the channel into a
     live, sliding-window HLS stream, one per channel, shared by its
     viewers and served under a channel token.
     - For: it plays in the existing web player for H.264/AAC, and has
       everything (b) gives.
     - Against: a new live runner (the existing remux is VOD-only),
       one FFmpeg per watched channel, and a few seconds more latency.
       It still can't play codecs that need a transcode (reading 9).
   - **(d) Per source or per client.** Proxied for the web player,
     with a direct option for native apps or the LAN.

   *Recommendation.* For the **web player**, the repo's facts point
   one way. It plays only HLS or a file, from an https page, so
   most channels (any `http://` one and all MPEG-TS) can't play there
   directly. Recommended: **(c)**. Whether native apps should also get
   a direct option, (d), the repo does **not** settle: no native video
   client exists yet (Phases 3 and 6). The counterweight is D32's
   accepted redirect. Its consequences (credentials handed on, the
   viewer's IP seen, no plan) are the same ones (a) carries.

3. **A `livetv` library, reached by grants.** Channels are not
   `media_items`, since they have no file; they live in LTV1's own
   tables. The D31 model applies: a library, the normal grants, and
   admin-only management. There is no per-channel access beyond the
   library grant (Dispatcharr has per-channel user levels). A profile
   that should see fewer channels gets a second library.
4. **Xtream Codes API: not in the first build.** A provider's M3U link
   (Xtream panels publish one) works as an `m3u` source. Xtream VOD
   and series are out: Parlour's libraries and the indexers cover
   them.
5. **Source addresses are secrets.** A source's URL and an XMLTV URL
   are treated like D32's enclosure URLs. They never appear in a log,
   a job's errors, a notice, Activity or web UI error text. The admin
   page shows the host and whether credentials are present, not the
   full value. They are left out of the bundle (D14: server secrets
   are never carried).
6. **Logos** go through the artwork cache (POD6). Viewers' browsers
   never contact the provider.
7. **Nothing is auto-discovered or auto-enabled (D42).** An HDHomeRun
   is added by address; its `discover.json` answers on an IP. There is
   no UDP broadcast discovery. A playlist's `url-tvg` is offered,
   never added. A new source starts with no channels picked in
   `chosen` mode.
8. **HDHomeRun guide.** The device serves no guide. SiliconDust's cloud
   XMLTV (`api.hdhomerun.com/api/xmltv`) needs the tuner's
   `DeviceAuth`, which rotates every 16–24 hours. The first build
   leaves it out; the admin adds any XMLTV source. A built-in fetch
   is a later add if wanted.
9. **Codecs the browser can't play.** US over-the-air ATSC 1.0 is
   MPEG-2 video with AC-3 audio. That comes from the ATSC A/53
   standard; SiliconDust's pages are silent on codecs. No browser
   decodes MPEG-2 video. So HDHomeRun OTA channels in the web player
   wait for Phase 2's transcode (T3), or an HDHomeRun EXTEND model's
   own `transcode=`. The same holds for any HEVC or AC-3 channel on a
   browser without them.
10. **Native apps.** CL1's bearer allowlist is audio only. Live TV
    routes take a web session (and the stream token) until a native
    video client exists (Phases 3 and 6). A native app then adds its
    routes to `BEARER_ROUTES`.
11. **Out of scope.**
    - Recording, DVR, timeshift storage, catch-up and provider
      archives (D42). The player may pause and rewind only within the
      live window it already holds.
    - `udp://` and `rtmp://` stream URLs.
    - Publishing Parlour's own M3U, XMLTV or HDHomeRun emulation,
      which are Dispatcharr's outputs.
    - Schedules Direct.
    - Per-profile channel favourites (Emby has them; not asked for).
12. **Bundle.** Format v1 is unchanged. The Live TV tables are left out
    (sources hold secrets, and the guide is re-fetched) or proposed for
    format v2 (channels, numbers and picks are an admin's work, like
    D40's match). LTV1 writes which, for veto.
13. **ARCHITECTURE §11's boundary.** "None of those should touch
    playback decisions, watch state, or the job queue." Live TV adds a
    job kind, which is the queue's designed extension (kinds are text).
    It also adds a live playback path, which is new playback code by
    nature. This is flagged so the review pass looks at that boundary
    on purpose.


---

## Review/fix loop (after Phase 13; kicked off 2026-12-02)

The loop takes the open findings of the chain so far and fixes them in
one PR: the TMDB credential, D40's format v2, CL6's readings 2 and 5,
the sullivan live-test findings of 2026-11-27 (A–C), `max_rating`, a
route for running the flow tests, and the LTV9/LTV10 discrepancies.

- [x] RF (L) **Review/fix loop**, scope items (a)–(h):
  - **(a) TMDB credential.** Send the account's read access token as
    `Authorization: Bearer`; keep a classic v3 key working.
  - **(b) Format v2 (D40, decided 2026-12-02, option b).** A book's
    match, an audiobooks library's precedence and
    `profiles.allow_explicit` travel; the reader takes v1 and v2.
  - **(c) CL6 readings 2 and 5.** The framework's plain-text 4xx answer
    as JSON; a failed AAC copy gets its own code.
  - **(d) Sullivan findings** of 2026-11-27: (A) ebooks and music
    libraries scanned to nothing in silence; (B) audiobooks in the ABS
    layout marked unavailable by the end-of-scan recompute; (C) video
    items never matched after a scan.
  - **(e) `library_access.max_rating`** enforced (it was stored and
    enforced nowhere).
  - **(f) A route for verifying the flows** that needs no ad-hoc
    harness.
  - **(g) LTV9's four discrepancies** (g1 tuner-upload sentence, g2
    `all`-source untick, g3 malformed-id answers, g4 DRM in the admin
    `available`).
  - **(h) LTV10's two discrepancies** (h1 no Live TV kind in the form,
    h2 Now Playing calls a station "live TV").

  **Done when:** every item above is fixed or answered in this note,
  the docs each fix touches say so, and the whole flow batch passes
  through (f)'s route, each flow on its own fresh database.

  *Done 2026-12-03* (started 2026-12-02; one PR):
  - **(a)** `crates/metadata/src/tmdb.rs`: a JWT-shaped credential (the
    read access token) goes as a bearer header; a 32-character v3 key
    still goes as `api_key` (TMDB documents no header form for it), and
    the client strips the URL from every error it returns, so the key
    never reaches job errors, answers or logs. `.env.example` recommends
    the token. Fixture tests cover both forms; `scan_findings_flow.rs`
    checks the stub sees a bearer header and no `api_key`.
  - **(b)** As D40 records (DECISIONS.md) and IMPORT-EXPORT.md §3,
    §5.4–§5.5 describe. `format_v2_flow.rs` round-trips the three
    fields and imports a v1 bundle. `listening_sessions` stays
    *Proposed* (D36 open); `livetv_channels`, `livetv_channel_streams`
    and `radio_favourites` stay *Proposed* and are not carried.
  - **(c)** `error.rs` `json_rejections`, layered in `http.rs`: an
    `/api/` client error in `text/plain` (only axum's own rejections)
    is re-sent as `{"error": {"code", "message"}}` with the same status.
    `AppError::ConversionFailed` is 500 `conversion_failed`.
    API-AUDIO.md §1 and §5.6 record both. A unit test in `http.rs`
    (`framework_rejections_are_json`) checks the rejections;
    `audio_profiles_flow.rs` checks the copy's code.
  - **(d) A.** Ebooks and music have no catalogue yet, by design
    (ROADMAP, "Growth after that"). `scan.rs` names them
    `UNCATALOGUED_KINDS`: triggering a scan of one is a 409 that says
    so, the nightly scan and the watcher skip them, and a scan queued
    from before the upgrade walks nothing and reports why. The form
    labels them "(not catalogued yet)".
  - **(d) B.** Two causes. A folder the walk couldn't look into was
    taken for a file and skipped in silence, so the root counted as
    walked cleanly and everything under it was marked missing:
    `walk.rs` `list_dir` now reports it as an error (a dangling symlink
    is still skipped quietly). And a root whose folder is literally
    empty (an unmounted mount point) is not trusted for missing-marking:
    its files are left alone and the scan says why
    (`scan.rs` `empty_roots`, `empty_root_message`). Audiobooks track
    `seen_paths` and use the same `mark_missing`. `scan_findings_flow.rs`
    checks that a rescan of an unchanged ABS-layout book keeps every
    track available.
    *Catalog flow:* the first version of the empty-root guard counted a
    root with no **media** as empty, so `catalog_flow.rs`'s C8 step
    (delete the only movie file, leaving its folder) kept the file
    available and failed at line 389. The test's expectation was right;
    the guard was narrowed to a root with no entry at all, and
    `catalog_flow` passes.
  - **(d) C.** Matching ran only when an admin pressed "Match
    metadata", so a fresh library stayed unmatched. Now a finished scan
    of a movies or shows library queues a `fetch_metadata` job with
    `only_new` (`metadata.rs` `queue_match_after_scan`) when a provider
    is configured and some top-level item has never been looked at (or
    a matched series has a newer episode); a match that matched
    something queues the artwork. With no provider nothing is queued,
    and the metadata routes answer 503 with what to set (`NO_PROVIDER`)
    instead of a 500 whose message was hidden.
  - **(e)** Migration `20261214000000_reviewfix_max_rating.sql`
    (`parlour_rating_level`, `parlour_rating_allows`), called by every
    query that checks a video item's grant; the grant route takes only
    a cap on the ladder (`libraries.rs` `RATING_LADDER`).
    `max_rating_flow.rs`.
  - **(f)** `scripts/run-flows.sh` and `docs/FLOW-TESTS.md`.
  - **(g)** and **(h)**: each discrepancy's own Done note in LTV9 and
    LTV10 says how it was fixed; LIVE-TV.md states the fixed behaviour.
  - **Flows:** the whole batch passed through `scripts/run-flows.sh`,
    each flow on its own new database; the PR lists each one.
  - **Not done:** nothing in scope was left. D36 stays open, as
    before.
  - **Readings made in the loop, for the owner's veto:**
    1. *Which TMDB credential goes in a header.* One that looks like a
       JWT (`eyJ…`, three dot-separated parts) is the read access
       token; anything else is a classic key and stays in the query.
       No setting chooses.
    2. *Format v2 is one bump for three fields*, as D40 (d) says; a
       v1 bundle carrying any of them is inconsistent and refused.
    3. *Only `text/plain` 4xx under `/api/` are rewritten*, keeping the
       status and using the framework's sentence as the message (cut at
       16 KiB). Codes: `bad_request`, `not_found`,
       `method_not_allowed`, `payload_too_large`,
       `unsupported_media_type`, `unprocessable`.
    4. *`conversion_failed` stays a 500*: the trouble is the server's
       file, not the request.
    5. *Ebooks and music are refused, not hidden.* The kinds stay
       creatable (the schema has them, and grants and folders keep);
       only scanning is refused, plainly.
    6. *An empty root is not trusted.* A library emptied down to
       nothing keeps its rows available until it holds something
       again: the price of never mass-marking from an unmounted disk.
    7. *The scan's match takes only what is new*, so a nightly scan of
       an unchanged library asks the provider nothing and a manual fix
       is never redone. "Match metadata" still asks for everything, and
       since D172 it asks for the record a title has.
    8. *`max_rating` covers video only*, on one ladder of US film and TV
       certifications (G/TV-Y/TV-G 0 … NC-17 5). A season or episode
       takes its series' rating. Under a cap, an unrated or off-ladder
       item is **hidden** (a capped profile is a child's: fail
       closed). A hidden item answers as one without a grant (404,
       absent from lists). Audiobooks and podcasts keep D41's explicit
       flag; Live TV and radio carry no rating.
    9. *The grant route refuses a cap off the ladder* (400 naming the
       ladder) rather than storing one that would hide everything.
    10. *The flow route never manages containers.* It creates a
        database per flow and runs `cargo test`; starting and removing
        the throwaway Postgres is the person's job (FLOW-TESTS.md), and
        it refuses a container named like a live instance's database.
    11. *A malformed channel id is 404 `no such channel`*, as every
        other Live TV route answers, rather than a JSON 400.
    12. *Live TV and radio in the library form show no folder box*, and
        send no paths, as the server refuses any.

---

## Cross-cutting (every phase)
- [x] D45: new profiles and grants are unrestricted; bundle imports do not set parental policy on this server.
- [x] D36(a) (decided 2026-12-07): `book_progress` travels in export
  format v3 — each profile's `books[]` and `episodes[]` in
  `user_data.json`, resolved by name on import, newer row wins.
  *Done 2026-12-07:* `bundle/` (types, the v3 gate in `check.rs`,
  `coverage.rs`), `export/`, `import/apply.rs`, the web import report's
  two tallies; fixture `tests/fixtures/bundle-v3/`; flow
  `format_v3_flow.rs`. Spec IMPORT-EXPORT.md §3, §5.6, §9.1, §12;
  DECISIONS D36(a). `listening_sessions` stays *Proposed* (§9.2);
  D36(b) (sign-in IPs in Activity) is still open.
  *(D36(b) is recorded as decided since: see the next item.)*
- [x] D36(b) (decided 2026-12-07, recorded 2026-12-12): **strip
  sign-in IPs from bundles.** Review M8.
  - Export bundles and nightly backups drop `detail.ip` from
    `auth.login` Activity rows (written at `auth.rs:650`; export
    copies `detail` verbatim, `export/mod.rs:893-903`).
  - Local rows keep the IP.
  - Import compares Activity rows without `detail.ip`, so a
    re-import into the source server adds no second copy.

  The spec goes in IMPORT-EXPORT.md. A flow checks that a bundle
  carries no IP and that a re-import adds no row.
  *Done 2026-12-24:* `export_flow` and `import_flow` check both. Bundles
  written before this still hold the IPs.
- [x] Review M6 (S, added 2026-12-12; REVIEW-2026-12-11 M6): **one
  transaction per file in the scanner.** For a new or changed file,
  the scanner upserts the `media_files` row with the new size and
  mtime (`catalog/src/scan.rs:568-591`). It then deletes and
  re-inserts the file's streams and subtitles (`:594-640`), each
  statement on the pool.
  - A stop, a crash or a database error between those statements
    leaves the file looking unchanged, with no streams, until the
    file itself changes.
  - T18 made stops clean but not atomic: a stop still cancels a
    running scan at its next `await`.
  - Fix: one transaction for each file's writes.

  Test: a flow makes one file's stream insert fail (a test trigger
  can refuse it) and sees the file re-probed at the next scan.
  *Done 2026-12-20:* a new or changed file's row, streams and subtitle
  tracks are written in one transaction; `video_facts_flow` refuses a
  stream insert by trigger and checks the file keeps its old state and
  is probed again.
- [ ] Tests: decision-engine tables (T2), matcher fixtures from
  the *real* library's folder names, API tests per milestone;
  CI keeps fmt + clippy `-D warnings` + tests mandatory
- [x] CI: add `cargo audit` + a Docker image build job once the
  Dockerfile matters (Phase 1.1 F8). *Done: the image is built on main;
  `cargo audit` runs nightly (review L9, D110).*
- [x] Backups: Postgres dump joins sullivan's existing backup run
  the day Parlour holds real watch state (Phase 1.2) — and the
  host backup script gets updated in the same change. *Done 2026-11-27:*
  `src/backup/backup-sullivan-tier1.sh` in `nuniesmith/scripts` dumps
  `parlour-db` nightly. Its restore rehearsal doesn't check that dump yet.
- [ ] Observability: `/healthz` in Uptime Kuma on freddy from the
  first sullivan deploy
- [ ] Security pass before ANY public listener: A1/A6/T9 are the
  checklist; no new public port without it
- [ ] Docs: every merged feature updates `docs/` + this file in
  the same PR; DECISIONS.md gets an entry for every judgment call

## Open review findings (REVIEW-2026-12-11; gathered 2026-12-13)

The 2026-12-11 review's findings that no item tracked
(REVIEW-2026-12-13 R12). Each was re-checked at `17da2c8`, and its
lines are as of then. None is placed in D49's order: the owner places
them. Those tracked elsewhere:
- M6 and M8 (D36(b)): Cross-cutting;
- M10: N10;
- L3: P2.0-0;
- H1–H3, M3–M5 and M9: built (T18–T23).

- [x] Review M1 (M): **the profile's audio language picks the
  video's sound.** *Done 2026-12-14 by T2 (D72).*
  - **Now:** the remux and the AAC remux map the first audio stream
    (`playback.rs:1795`, `0:a:0?`). The profile's `audio_lang` only
    keys forced subtitles (`:1341`).
  - **Fix:** take the profile's language, then the default track,
    then the first. Map that stream, and add its index to the cached
    copy's stamp.
  - **Where:** T2 proposes to take it.
  - **Test:** `decide()` rows, and a flow with a two-track file.
- [x] Review M2 (S): **subtitle languages across naming systems.**
  *Done 2026-12-14 (D73).* `parlour_core::language` reduces ISO 639-1,
  both forms of 639-2, BCP 47 tags and English names to one key. The
  subtitle and audio picks match by it, and the sidecar parser reads
  every form (`.en.hi` is SDH). Stored values are unchanged.
  - **Now:** `split_sidecar_name` (`catalog/src/walk.rs:67`) takes
    only two- and three-letter codes. So `Movie.pt-BR.srt`,
    `Movie.zh-Hans.forced.srt` and `Movie.English.srt` are never
    attached (REVIEW-2026-12-11 Appendix A).
  - **Fix:** accept BCP 47 tags and English names, normalised to one
    form, and match the profile's preference the same way.
  - **Test:** Appendix A's names, as unit fixtures.
- [x] Review M7 (L): **editions, multi-part, anime and multi-episode
  files.**
  - **Now:** the parser drops `{edition-…}` and keeps `cd1`/`cd2` as
    two items. It doesn't read anime's absolute numbers or dated
    daily episodes, and reads `S01E01E02` as episode 1 alone
    (Appendix A).
  - **Next:** a design first, for how editions and parts are stored,
    and a DECISIONS entry.
  - *Design proposed 2026-12-22:* `docs/EDITIONS-AND-PARTS.md`, with
    four questions for the owner and five build steps. No code until
    they are answered and recorded.
  - *Counted 2026-12-22:* 803 show files are stored as films. The parser
    now reads the shapes of 794 of them (`S2024E05`, `S01 E05`,
    `Show Season 1/Episode 5`, and `Show - 101 - Title` in its season's
    folder, D116).
  - *Existing titles, 2026-12-22 (D117):* the next scan moves those films
    to their episodes with their history. Back up the database before
    starting an image that has this.
  - *Episode names, 2026-12-23 (D134):* one entry for a file holding
    several episodes, titles that start with a number, `Specials` folders
    and four-digit episodes. The next scan corrects existing titles. Still
    open: editions, parts and dates, until the library needs them.
  - *Apps, 2026-12-24:* iOS, Android and Fire TV show "1–2" too.
  - *Dates and running numbers, 2026-12-25 (D157):* read in Shows libraries,
    matched by air date, and shown as dates everywhere. The next scan reads
    every name again, so back up first.
  - *Editions, 2026-12-25 (D158):* a film's page offers its editions on the web,
    and resume returns to the one last played.
  - *Parts, 2026-12-25 (D159):* a film or episode split over several files plays
    as one on the web, with one place.
  - *Apps, 2026-12-25 (D160):* iPhone, Android and Fire TV offer the editions and
    go from part to part. A download keeps the chosen edition.
- [x] Review M11 (S): **grants can't be revoked.**
  - **Now:** there is only `POST /api/v1/admin/libraries/{id}/access`
    (`libraries.rs:592`).
  - **Fix:** a `DELETE` beside it, and a remove button on the
    library's access list. From then on, requests to that library are
    refused.
  - **Test:** a flow that grants, revokes, and is refused.
  - *Done 2026-12-20:* `GET /api/v1/admin/library-access` lists every
    grant, `DELETE /api/v1/admin/libraries/{id}/access/{profile_id}`
    removes one, and Server → Users shows the list with Remove.
    Re-granting from the UI still clears a cap (REVIEW-2026-12-03 M3).
- [x] Review M12 (M): **export holds every carried row in memory.**
  - *Done 2026-12-24 (D138):* measured, and not streamed: about 55 MB
    and half a second at Sullivan's size. An export whose documents
    are too large to import now fails instead of reporting success.
    Numbers: `docs/IMPORT-EXPORT.md` §11, "Size".
- [x] Review L2 (S): **a paid feed's address can reach the log.**
  - **Now:** an import error path formats the feed URL into the
    job's errors and the log (`import/apply.rs:1555`, `:1594`).
  - **Fix:** name the show by its library and title.
  - *Done 2026-12-21:* both errors name the episode's guid and the
    show's library.
- [x] Review L4 (M): **subtitle extraction runs inside the request.**
  - **Now:** each concurrent request for the same uncached track
    starts its own FFmpeg. No charset is given for a non-UTF-8 SRT.
    A cached VTT goes stale when its sidecar changes in place, since
    it is keyed by the track id.
  - **Fix:**
    - one extraction per track, waited on by the others (T13's claim
      fits);
    - a charset guess for non-UTF-8 SRT;
    - the sidecar's size and mtime in the key.
  - *Done 2026-12-21 (D112):* concurrent requests for a track wait for
    one extraction; a sidecar that is not UTF-8 is read as Windows-1252
    instead of failing with 500; a copy older than its sidecar is made
    again. The key stays the track id (D112 says why), and an extraction
    is stopped after 10 minutes. `playback_flow` covers all three.
- [x] Review L5 (S): **subtitle format classification.**
  - **Now:** `.sub` counts as text, whether it's VobSub (pictures) or
    MicroDVD (text). `.sbv` is scanned but hidden. `.idx` and `.sup`
    aren't scanned.
  - **Fix:** tell `.sub` by its content, or by an `.idx` beside it.
  - *Done 2026-12-21 (D113):* a `.sub` with an `.idx` beside it is one
    VobSub track, listed by the `.idx`; a `.sub` alone is MicroDVD,
    SubViewer or VobSub by its first bytes; `.sup` is PGS. Existing rows
    take the format on the next scan. `.sbv` is no longer scanned, since
    FFmpeg can't read it. Picture sidecars are listed but not offered in
    the picture-subtitle note, which only embedded tracks can honour.
    `catalog_flow` covers it.
- [x] Review L6 (S): **jobs table hygiene.**
  - **Now:** nothing deletes from `jobs`, `errors` grows without
    bound, and four job kinds are never queued.
  - **Fix:**
    - delete finished jobs after a set time (*proposal:* 30 days);
    - cap `errors`;
    - drop the four kinds, or queue them.
  - *Done 2026-12-21 (D110):* the nightly `purge_activity` job deletes
    jobs finished over 30 days ago; a job keeps its first 99 errors and
    its latest; `extract_subtitles`, `download_subtitles`,
    `generate_artwork` and `reconcile_requests` are gone.
- [x] Review L7 (S): **a first run without the admin variables is
  silent.**
  - **Now:** `bootstrap_admin` returns without a word when both
    variables are unset (`auth.rs:272-279`).
  - **Fix:** one `warn!` when `users` is empty.
  - *Done 2026-12-21.*
- [x] Review L8 (S, docs): **placeholder crates, and ARCHITECTURE
  §10–§11.**
  - **Now:** `subtitles`, `integrations` and `discord` are still
    unused by the server. T1 put `transcode` to use. The queries live
    in `server` and `catalog`, not in `db`.
  - **Fix:** write §10–§11 for the layering the code has, or plan the
    move.
  - *Done 2026-12-22 (D115):* ARCHITECTURE §10 describes the crates as
    built, which crate may use which, and where subtitles and
    integrations live; §6, §8 and §11 match. The `subtitles` and
    `integrations` stubs are removed. `discord` stays: it is the
    optional bot behind the server's `discord` feature, which CI
    checks.
- [x] Review L9 (S): **CI gaps.**
  - `npm run check` in `ci.yml` (clean today: 0 errors and 0
    warnings over 286 files).
  - A scheduled run of the DB flows on Postgres 17.
  - `cargo audit`, also in Cross-cutting.
  - A `HEALTHCHECK` on `/healthz` in the Dockerfile.
  - *Done 2026-12-21 (D110):* CI runs `npm run check`; `nightly.yml`
    runs `cargo audit` and every flow on Postgres 17 each day; the image
    has a `curl` health check.
- [x] Review L10 (S): **web player polish (what T22 left).**
  - Picture-in-picture.
  - The keyboard page's live-player keys.
  - Page titles for Live TV, podcasts, devices and listening, which
    are missing from `web/src/routes/+layout.svelte`'s title maps.
  - *Done 2026-12-21:* both players have a picture-in-picture button and
    `P`, where the browser offers it (`lib/pip.ts`); Web Settings →
    Keyboard lists the live player's keys and `P`; the admin Live TV and
    Podcasts pages (and their sub-pages) and the Listening and Devices
    settings have their titles.
- [x] Review L11 (M): **search scope.** Search finds top-level items
  and people only (`discover.rs:220`). Add episodes, podcasts,
  channels and stations.
  *Done 2026-12-21 (D114):* `GET /search` adds `episodes`, `podcasts`,
  `channels` and `stations`, each under its own list's access rule; the
  web search page shows them, and a station opens the radio page on it.
  The apps keep reading `items` only. `search_flow` covers the rules.
- [x] Review L12 (S): **stream tokens live 6 h** (`playback.rs:98`).
  Shorter, with refresh. Goes with T9. *Done 2026-12-16 by T9 (D86),
  another way:* the life stays 6 h, but every request re-checks the
  account and the profile's access, so a token ends with the access.
- [x] Review L13 (S): **a watch-registration error is dropped**
  (`catalog.rs:866`). Log it, and try again at the next scan.
  *Done 2026-12-21:* logged once and retried at each one-minute reload.
- [x] Review L14 (M): **`list_items` is unpaginated**
  (`catalog.rs:80`). Keyset pagination, which the mobile app needs.
  *Done 2026-12-21 (D111):* optional `limit` (1–500) and `after=<last
  item id>` page in any sort; without `limit` the list is whole, so the
  web page and current apps are unchanged.
- [x] Review L15 (S): **two people racing on one invite** can both
  get an account. The loser's account stays
  (`invites.rs:192`). Create the account and use the invite in one
  transaction. Goes with T9. *Done 2026-12-16 by T9 (D86).*

## Research spikes (timeboxed, do before the milestone that needs them)
- [ ] R1 (2 h) sqlx 0.9 vs 0.8 breaking changes → feeds F2/D6
- [ ] R2 (2 h) Real-library naming census: dump the actual movie/TV
  folder names, count how many carry TMDB/TVDB ids → sizes MD2
- [ ] R3 (1 h) Pull one full Emby `UserData` export from Jordan's
  running Emby → fixture for E1/E2 tests
- [ ] R4 (2 h, Phase 2) libplacebo tonemap flags on the RTX card in
  sullivan + NVENC session limits on consumer drivers
- [ ] R5 (1 h, Phase 3) Media3 on Fire OS: which Fire OS versions
  on the household sticks, ExoPlayer subtitle support matrix
- [x] R6 (1 h, before T11) **Sullivan GPU inventory**: which GPU
  is actually in sullivan (the NVENC session math assumes
  GeForce; an Intel-only box makes QSV *throughput* the limit)
  + a real concurrent-encode benchmark on that hardware.
  *2026-12-12: the owner says a GeForce card (D48). The exact
  model and the benchmark are still owed.*
  *Done 2026-12-21 (D109):* a GeForce GT 710 (GK208B, Kepler) on
  `nouveau`, which no current NVIDIA driver supports, so Sullivan has
  no hardware encoder. Software encoding measured 137 Mpx/s
  (`docs/HARDWARE-CHECKS.md`). A concurrent hardware benchmark waits
  for a newer card.
- [x] R7 (5 min, owner, gates N8) **TV OS check — DONE
  2026-11-11: Fire OS 8.1.8.5** (owner read it off the set).
  Not Vega OS: the TV runs Android apps and sideloads APKs.
  N8 (Android TV flavour) is the TV path; N9 (Vega) stays
  parked unless a Vega device is ever owned
- [ ] R8 (2 h, before T16) TV built-in browser viability: does
  the Ember TV's browser run MSE + hls.js at usable speed?
- [x] R9 (1 h, before T15/N7) Pin hls.js + Media3 versions in
  the lockfiles and re-check every ABR default in T15/N7
  against the *bundled* versions' docs (defaults drift).
  *hls.js done 2026-12-12 (T24, D65):* pinned to exactly 1.7.4,
  and T15's values re-checked against it. Media3 1.6.1 locked and
  checked against the published sources for N7 (D95).
