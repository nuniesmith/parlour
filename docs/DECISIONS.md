# Parlour — decisions log

The calls made before and during the repo setup, newest last.
Changing one means editing this file in the same PR that changes
the code.

## 2026-11-10 — Name and repo

- Name: **Parlour** (Canadian spelling). Repo:
  `nuniesmith/parlour`, public.
- A proper trademark / domain / app-store clearance check is still
  owed before brand assets or store listings. Store display name
  will need a qualifier ("Parlour — Personal Media Server").

## 2026-11-10 — What Parlour is

- Mission (owner's words): what Emby and/or Jellyfin are doing, but
  better, with Rust, and something to grow with.
- Clean-room original implementation inspired by Emby / Jellyfin /
  Silo behaviour. **Not a port** — porting Silo (AGPL) would make
  Parlour an AGPL derivative, and "Silo" is trademarked.
- Replaces the owner's current Emby install. Fire Sticks are the
  primary TV client today and stay first-class.
- Licence: **MIT** (decided 2026-11-10, after the scaffold first
  carried a proprietary placeholder). `LICENSE` is in the repo
  root and the Cargo metadata says `MIT`.

## 2026-11-10 — Ports

- Parlour uses **its own ports**: **8585** for HTTP (the single
  listener: web UI, API, streaming) and **8586** reserved for
  HTTPS if Parlour ever serves TLS directly instead of behind a
  reverse proxy. Deliberately NOT Emby/Jellyfin's 8096 or Silo's
  8090. Nothing else on the media host uses 8585/8586.

## 2026-11-10 — Deployment, naming, sessions (D2–D7, defaults accepted)

- **D2 Public TLS:** a reverse proxy on sullivan (Caddy)
  terminates HTTPS and forwards to Parlour on localhost:8585.
  Parlour does not serve TLS itself; port 8586 stays reserved.
- **D3 Names:** `parlour.7gram.xyz` is the tailnet/LAN name
  (7gram names are tailnet-only in practice). The public route
  is IP/DDNS straight to the sullivan proxy — the same pattern
  the truck uses to reach Emby today.
- **D4 Host:** sullivan is the production host.
- **D5 TMDB key:** created by Jordan when the metadata
  milestone (1.4) starts; lives in the server `.env`, never
  in the repo.
- **D6 Versions:** workspace deps bumped to current (axum
  0.8.9, sqlx 0.9) as task F2, before Phase 1 code uses them.
- **D7 Sessions:** hand-rolled, DB-backed; cookie carries a
  random token, the DB stores only its hash.

## 2026-11-10 — Stack

- Rust, Axum + sqlx on PostgreSQL, single binary.
- SvelteKit 2 / Svelte 5 web UI, built static and embedded in the
  binary. Web UI ships **first**, then the Android app, then iOS.
- FFmpeg/ffprobe as subprocesses. No transcoding engine, no libav
  bindings.
- Jobs in Postgres. No Redis, no plugin system, no clustering
  until a real need shows up.

## 2026-11-10 — Playback and subtitles

- Direct play by default; remux next; transcode only on need
  (client codec, remote bandwidth, HDR tone mapping, subtitle
  burn-in) — and the UI always shows which and why.
- Transcoding backs every vendor: NVIDIA NVENC primary, Intel
  Quick Sync, AMD VAAPI/AMF, software fallback. "Works" means a
  real test encode passed, not just a driver present.
- Subtitles are first-class: index all streams at scan time,
  forced-track logic, picture subtitles rendered natively where
  the client can, burned in only where it cannot.

## 2026-11-10 — Users and remote access

- Friends/family **connect to the owner's server**; they do not
  run their own. Multi-user (accounts, profiles, per-user watch
  state, library access, rating limits) is core, Phase 0/1.
  Invite-only sign-up. Easy self-host install is secondary.
- A server entry in a client holds several addresses, tried in
  order: **LAN -> Tailscale -> public**. Tailscale is the primary
  remote path for most people; the public path exists for cases
  like a Fire TV in the truck (today's Emby pattern: public IP,
  port 8096). The public listener gets HTTPS, rate-limited auth,
  and no unauthenticated admin surface.

## 2026-11-10 — Clients and publishing

- Clients are thin: connect, browse, play. All catalog and
  transcoding live in the server.
- One Kotlin app (Media3) for Android phone + Android TV / Fire
  TV. The TV build is streaming-only; offline downloads, if any,
  belong to the phone build. No Google Play Services dependencies.
- iOS (Swift/AVPlayer) comes last.
- The Android/Fire TV app will probably be **published to the
  Amazon Appstore** (Canada) to make installs easy for friends.
  That means: a separate reviewer demo server with public-domain
  sample media and a test account, a privacy policy, store assets,
  and a cleared name — all before submission.
- Vega OS Fire TV sticks don't run Android apps; supporting them
  is a separate, later decision.

## 2026-11-11 — ABR, caching, recommendations, requests, client order

From the ABR/recommendations/clients research of 2026-11-11
(full report kept with the project's research notes).

- **D8 Adaptive streaming:** Netflix-style ABR instead of a
  manual bitrate picker. HLS ladder (5 H.264 rungs, 360p–1080p,
  shared AAC track), 6 s segments / 2 s GOP, CMAF/fMP4, one
  multi-output FFmpeg per session, ~120 s transcode-ahead.
  HLS-only for v1; DASH would be a manifest over the same
  segments. Client players measure and switch; the server
  only offers rungs. GPU session budgets are a design input
  (GeForce NVENC: 12 sessions/system), with admission control
  instead of failed FFmpeg spawns.
- **D9 No Redis:** segments are cached on filesystem/SSD with
  a Postgres cache index (LRU, pinning for partially-watched
  items). Redis/Memcached never hold segment bytes. Jobs and
  sessions stay in Postgres. Revisit only for multi-node.
- **D10 Recommendations:** content-based + TMDB edges,
  SQL-scored per profile. No collaborative filtering / ML —
  it cannot work with a handful of users.
- **D11 Requests:** Seerr-shaped lifecycle native to Parlour;
  Sonarr/Radarr called directly (`/api/v3`); Prowlarr never
  called for requests (indexer sync only, health at most);
  Lidarr is `/api/v1`.
- **D12 Client order:** web first (it is the ABR test vehicle,
  including on the TV's browser), Android phone next, TV
  native deferred, iOS after Android. **TV OS correction:**
  the owner assumed his new built-in "Ember" TV runs Vega OS;
  Amazon's own device table lists the Ember Artline (2026) as
  Fire OS 8 (Android 11) — Vega OS 2.0 is sticks-only so far.
  The TV's About screen (build model / OS version) is the
  deciding check (TODO R7). **R7 DONE 2026-11-11: the set
  reports Fire OS 8.1.8.5** — TV app = Android TV flavour,
  sideloadable. Vega/Kepler support stays a parked, separate
  app track, started only if a Vega device is owned.

## 2026-11-11 (late) — Web UI shape, import/export, segments

From the owner's Emby Dashboard screenshots and testing
directions, 2026-11-11 evening.

- **D13 Web UI follows Emby's information architecture:**
  sidebar shell with grouped sections (web settings /
  per-user preferences / server admin tree), a server
  Dashboard (info card with version, port, LAN/tailnet/
  public URLs; notices banner; Alerts rail), Now Playing
  session cards showing the stream decision per stream,
  and an Activity feed. The owner already knows where
  everything is in Emby; Parlour should not make him
  relearn it. Clean-room rule applies: layout patterns and
  IA yes; Emby code, assets, icons, wording, branding no —
  Parlour branding and tokens stay. Non-goals from Emby's
  tree: Premiere/paywall, Live TV, DLNA, Camera Upload,
  Cinema Intros, plugin store. Spec + gap analysis:
  `docs/WEBUI-EMBY-NOTES.md`; tasks: TODO Phase 7.
  *(Live TV reversed 2026-11-29 by D42: in scope, watch-live
  only, Phase 13; DVR stays out.)*
- **D14 Import/export everything + sidecar metadata:** one
  integrated system with two halves. (1) A versioned export
  bundle carrying users/logins (hashes, behind an explicit
  admin confirm), profiles + preferences, library
  definitions + access grants, catalog metadata, watch
  history, and segments — importable into a fresh install
  with a dry-run report, idempotent, never deleting by
  default. Server secrets (API keys etc.) are never in the
  bundle. (2) Per-item metadata sidecars stored **with the
  media files** (`<name>.parlour.json`), scanner-authoritative
  over provider lookups, so metadata travels when files
  move. Split of record: *item* metadata lives in sidecars;
  *per-user* state (watch history, logins) lives only in
  the bundle. Media mounts stay read-only unless a library
  explicitly opts into sidecar writing. Tasks: TODO Phase 8.
- **D15 Segments + autoplay:** intros/credits are a
  first-class per-episode record (`media_segments`) with a
  source + confidence. Detection order: chapter markers →
  cheap heuristics → audio-fingerprint correlation across a
  season's episodes (the intro-skipper method, implemented
  from the algorithm, no borrowed code); manual edits win
  over all auto sources; a low-confidence result is no
  segment, never a guess. The player gets Skip Intro /
  Skip Credits (per-profile: button / auto / off) and
  next-episode autoplay behind a 10 s countdown card
  (per-profile toggle, default on), riding the existing
  start/progress/stopped reporting so Continue Watching
  and the recommendation affinity stay truthful.
  Tasks: TODO Phase 9.

## 2026-11-12 — Notices (UI5)

Asked of the owner while building UI5, answered the same day.

- **D16 Disk check scope and the restart notice:** the
  Dashboard's low-disk notice looks only at the folders
  Parlour itself writes to — the cache and artwork
  directories. Media drives are deliberately not checked: a
  nearly full media drive is the normal state of a library
  and would be a permanent false alarm. Thresholds are fixed
  sizes, not percentages: **warning below 5 GB free, error
  below 1 GB**. The "restart the server to apply changes"
  notice exists in the model and is shown in the Dashboard
  banner, but nothing raises it yet — all configuration is
  read from the environment at startup, so a running server
  cannot know it changed. The first runtime-editable setting
  (UI6 General) is what will raise it; it clears itself at
  the next start.

## 2026-11-15 — Segment heuristics (SEG2)

Asked of the owner while building SEG2, answered the same
day: option (b) of the two put to him. The numeric defaults
below were set by the assistant and are recorded here so
SEG2's tests can assert against them; the owner can change
any of them with a word.

- **D17 Heuristic segments get their own source:**
  black-frame + silence guesses are stored with
  `source = 'heuristic'`, never as `chapters` — a guess
  must stay distinguishable from a real chapter marker in
  the editor and everywhere the source is shown. The
  `media_segments` source CHECK widens to
  ('chapters', 'fingerprint', 'manual', 'heuristic') and
  `SegmentSource` gains a `Heuristic` variant. Tie-break
  order in `effective_segments` becomes manual →
  chapters → fingerprint → heuristic. Chapter-named rows
  from ffprobe are stored at confidence 1.0, with no
  threshold. A heuristic row is written only when a
  black-frame run and a silence run align — the runs
  overlap, or the gap between them is at most 2 s — and
  the span sits at the head or the tail: an intro span
  starts within the first 120 s of the file; a credits
  span ends within the last 120 s. Heuristic rows are
  stored at a fixed confidence of 0.5. Playback floor:
  `effective_segments` serves only rows at confidence
  0.6 or above, so a heuristic row never reaches the
  player — D15's "no segment, never a guess" still holds
  for playback. Heuristic rows exist for the SEG4 editor
  and as starting points SEG3 can confirm or replace.

## 2026-11-15 — Segment spans and scanning (SEG2)

Put to the assistant by the SEG2 run as three suggestions,
accepted the same day under the owner's standing
instruction to keep the chain moving; recorded here so
SEG2's tests can assert against them.

- **D18 How SEG2 builds spans and scans:** an intro is
  the gap between two consecutive breaks (black-frame or
  silence runs), where the file's start counts as a
  break: the first break starts within 120 s (D17's head
  bound), the gap is 15–120 s long, and the first match
  wins. Credits run from a break to the next break or
  the end of the file, end within the last 120 s, and
  are at least 15 s long. Detection scans only the first
  300 s and the last 600 s of a file. Black-frame runs
  count from 0.5 s at ffmpeg's built-in pixel
  thresholds; silence is anything below −50 dB lasting
  at least 0.5 s. D17's playback floor (0.6) applies to
  automatic sources only — a manual row always wins,
  per D15, whatever its stored confidence.

## 2026-11-15 — Segment tie-breaks (SEG2)

Put to the assistant by the SEG2 run as three proposed
tie-breaks, accepted the same day under the owner's
standing instruction to keep the chain moving; recorded
here so SEG2's tests can assert against them.

- **D19 Segment tie-breaks:** when several credits
  spans qualify, the one nearest the end of the file
  wins — the tail's mirror of the intro's "first match
  wins". A chapter titled "Opening Credits" is an
  intro, not the credits: it plays at the top of the
  episode, and calling it the credits would start
  next-episode autoplay there. When several chapters
  name the same kind, the earliest wins — so "Credits"
  beats a later "Post-Credits Scene".

## 2026-11-15 — Fingerprint matching and cache (SEG3)

Put to the owner by the SEG3 run as a proposed decision
after measuring on synthetic files, and approved by the
owner the same day as proposed; recorded here so SEG3's
tests can assert against it. Measurements behind it:
with the rules below, intros came out at 44.8–46.3 s
(true 45 s) and credits at 39.9–40.9 s (true 40 s);
unrelated audio never matched for more than 1.7 s;
30 s of silence produced a 28.8 s false match, which
is why the silence guard exists; and agreement across
the whole season, not a single pair, is what separates
the intro from a shared background melody.

- **D20 Fingerprint confidence, matching, windows and
  cache:** confidence is match quality × season
  agreement. Quality is the share of the segment's
  points that match within 6 bits. Agreement is
  1 − 0.5ⁿ, where n is how many other episodes in the
  season share the segment. Results below 0.6 are not
  stored at all. In practice a segment needs at least
  3 episodes sharing it, so 2-episode seasons never
  get fingerprint segments. Segment length is a gate
  (below), not a factor in confidence — this departs
  from the TODO's "match length/quality" wording and
  is confirmed. Matching: at most 6 of 32 bits may
  differ per point; gaps up to 1 s are allowed; at
  least 80% of points must match; silence guard — at
  least half the points must be distinct values. Every
  qualifying shared stretch between two episodes
  counts as a candidate, not only the longest; each
  episode keeps the one most of the season agrees on,
  with edges taken as the median. Search windows: the
  first 25% of the episode (capped at 10 min) and the
  last 600 s. Intro is 15–120 s (D18's limits);
  credits are at least 15 s and end within the last
  120 s (D17's limit). Fingerprinting runs inside the
  existing `detect_segments` job, after SEG2's pass. A
  season with any new or changed episode is
  re-matched as a whole, replacing only its
  fingerprint segments; manual, chapter and heuristic
  segments are never touched. Fingerprint segments
  are stored only where the chapters left the intro
  or credits open, as SEG2 does. Seasons with fewer
  than 3 usable episodes are skipped. Cache: the key
  is the SHA-256 of the file size plus its first and
  last 4 MiB. Fingerprints are stored in a new
  Postgres table (about 40 KB per episode, roughly
  400 MB per 10k episodes); fingerprints no file
  references any more are deleted.

## 2026-11-19 — Segment editor defaults (SEG4)

Put to the owner by the SEG4 run as four proposed defaults after
reading the segment and playback code, and recorded the same day
under the owner's standing instruction to keep the chain moving;
recorded here so SEG4's tests can assert against them.

- **D21 Segment editor (delete semantics, preview, manual limits,
  placement):** deleting a detected segment stores a manual "no
  segment of this kind here" marker that beats detection and
  survives re-runs; deleting the marker hands control back to
  detection. Deleting only the manual row would leave a wrong
  detected intro undeletable, and deleting any row outright would
  let a deleted fingerprint intro come back when the next episode
  of an airing show arrives, contradicting D15's "manual edits win
  over all auto sources". The marker needs a migration and a change
  to how playback picks segments. "Preview from here" opens the
  player at that time and reports nothing: today's player cannot
  seek to a time, any playback report at >=90% marks the item
  played, and starting playback adds a play — so previewing
  through the normal path would mark the episode played for the
  admin's profile. Manual rows are validated only on start before
  end and both times within the file. The D17/D18 length and
  position rules do not apply to manual rows, and kinds may
  overlap. The editor lives as an admin-only Segments section on
  the item page (`/item/[id]`), for any item with a playable file,
  movies included — there is no separate item admin view in the
  code.

## 2026-11-19 — Skip in the player (SEG5)

Put to the owner by the SEG5 run as proposed defaults after reading
the segment and playback code, and recorded the same day under the
owner's standing instruction to keep the chain moving; recorded here
so SEG5's tests can assert against them. The owner reviews
everything afterwards and can amend it.

- **D22 Skip in the player (re-entry, preview, recaps, full
  screen):** a skip jumps to the segment's end; credits that run
  to the end of the file end playback there, and the stopped
  report marks the item played under the usual rules. The player
  offers skips for recaps as well as intros and credits, under the
  same per-profile mode. In auto mode a segment is skipped the
  first time playback reaches it (including when playback starts
  inside it), with a short "Skipped the intro" notice; seeking back
  into a segment already skipped plays it and offers the Skip
  button instead, so there is at most one automatic skip per segment
  per playback. A preview (D21) never skips by itself and shows the
  Skip button whatever the profile's mode. So the button can be seen
  in full screen, F and a new full-screen button put the whole
  player area in full screen, and the browser's own full-screen
  button is hidden where the browser allows it (Chromium-based
  browsers); in Firefox and Safari it stays and shows the video
  without the button.

## 2026-11-19 — Autoplay next episode defaults (SEG6)

Put to the owner by the SEG6 run as six proposed defaults after
reading the segment and playback code, and recorded the same day
under the owner's standing instruction to keep the chain moving;
recorded here so SEG6's tests can assert against them. The owner
reviews everything afterwards and can amend it.

- **D23 Autoplay next episode (next-episode choice, card vs Skip
  Credits, played-on-fire, resume, cancel, preview):** the next
  episode is the next in series order (season, then episode,
  into later seasons), played or not, skipping episodes with no
  available file — the 1.6 next-up query's unplayed-only filter
  would stop a rewatch from rolling, against Phase 9's
  hands-free goal, and playback-info refuses an item with no
  playable file. While the countdown card is up it replaces
  Skip Credits and the automatic skip, so Play now does the
  skipping; after Cancel, the credits get the Skip button
  whatever the profile's mode. Firing is treated like D22's
  Skip Credits: if the credits run to the end of the file the
  stopped report is at the end so the episode counts as played,
  otherwise the actual position is reported; then the start
  report for the next episode is sent. A partly watched next
  episode resumes from where the viewer left off, with no
  resume prompt — a prompt would stall the roll; played
  episodes restart from the beginning (*or where a second
  viewing stopped, D183*). Cancel turns autoplay
  off for the rest of that viewing: the card does not come
  back at the end of the file or when going back into the
  credits. The countdown waits while the video is paused, but
  keeps running once the video has ended. A preview (D21)
  gets no card and no autoplay.

## 2026-11-19 — Still-watching prompt defaults (SEG7)

Put to the owner by the SEG7 run as six proposed defaults after
reading the segment and playback code, and recorded the same day
under the owner's standing instruction to keep the chain moving;
recorded here so SEG7's tests can assert against them. The owner
reviews everything afterwards and can amend it.

- **D24 Still-watching prompt (interaction, counting, asking card, once, scope, wording):** an interaction is a key press, click, tap or scroll-wheel turn anywhere on the player page, including the browser's own controls and the card, Skip and full-screen buttons, or a play, pause, seek or volume change the player didn't make itself (media keys, picture-in-picture). The player's own actions don't count (the roll's pause and play, auto-skip, the resume seek), and moving the pointer alone doesn't count — on a TV browser whose remote only moves an on-screen cursor, only a click counts. Only rolls the countdown fired count: Play now is an interaction, so it starts the count over and its roll doesn't count. With no interaction the viewer gets the episode they started plus three autoplayed ones, and the card at the end of the fourth asks. The asking card comes up at the same moments as the countdown card, says "Still watching?", has no countdown, and offers Keep watching (plays the next episode now) and Stop (exactly what D23's Cancel does). It waits as long as it takes; meanwhile the credits play to the end and stop there with the usual stopped report, so that episode counts as played, as it does today, and nothing else plays. Any other interaction also answers it, and it turns back into the normal 10 s countdown. It asks once and doesn't repeat itself; after an answer the count starts over, so it asks again after three more autoplays. The count is kept only in the open player page: a roll keeps the same page so the count carries across it, while a reload, Back/Forward or opening another item starts it over. Nothing is stored on the server, there's no new preference (it's on whenever autoplay is), the threshold is fixed at 3, and a preview (D21) never asks. Wording is "Still watching?", "Keep watching" and "Stop", avoiding "Continue Watching", which is already the name of a Home rail.

## 2026-11-20 — Export bundle scope (XFER1), decided 2026-11-24

Put to the owner on 2026-11-20 while specifying XFER1 (the D14
bundle). The question wasn't written into this file at the time;
the 2026-11-23 section below only reserved the number. Its three
parts are those the owner's answer covers: does the bundle carry
recent searches (UI9's per-profile `recent_searches`), does it
carry the Activity feed (UI4's `activity` table), and may
password / PIN hashes sit in a plain, unencrypted zip?

- **D25 — DECIDED 2026-11-24: recent searches IN, Activity IN,
  hashes in a plain zip OK.** The owner's answers (2026-11-24):
  (1) recent searches are **in** the bundle; (2) the activity feed
  is **in**; (3) password and PIN hashes may go in a plain,
  unencrypted zip — "hashes should be okay in plain". What follows
  for XFER1: recent searches travel with each profile, next to its
  preferences (where `WEBUI-EMBY-NOTES.md` §UI9 suggested); the
  Activity rows travel as the server holds them (UI4's 90-day
  retention bounds them), keyed by username and item `stable_key`
  like the rest of the bundle rather than by database ids; and the
  bundle needs no encryption layer. D14's explicit admin confirm
  with a warning before hashes leave the server still stands —
  D25 removes the need for encryption, not the confirm. Server
  secrets stay out (D14). The audio tables (`book_progress`,
  later podcast progress) weren't part of the question; see
  `AUDIOBOOKS-PODCASTS.md` → "Interplay". This unblocks the XFER
  chain (XFER1 first).

## 2026-11-23 — Audiobooks, podcasts, audio clients (decided 2026-11-24)

**Decided by the owner on 2026-11-24** (recorded the same day).
His overall rule: Parlour builds its **own** audiobook server and
its **own** clients (D26), and for everything else it **mirrors
what Audiobookshelf (ABS) does** wherever ABS has an equivalent.
Where ABS has none (for example Overcast-style Smart Speed /
Voice Boost, or audio on the Fire TV), the entry says **"no ABS
equivalent — deferred until Jordan asks"** instead of inventing
an answer. The ABS behaviour cited below was checked on
2026-11-24 against ABS's documentation and its server source on
`master` (behaviour only; nothing copied, per the clean-room
rule). Where the AB1–AB5 build differs from ABS, the difference is
listed as follow-up work in `AUDIOBOOKS-PODCASTS.md` →
"Follow-up from D28–D35", not left silently.

Each entry keeps the question as it was put on 2026-11-23, under
*Question as put*. The original preamble follows.

Raised while planning Phases 10–12 (`docs/AUDIOBOOKS-PODCASTS.md`).
**None of these is decided.** Each entry gives the question, the
options with their costs, and, where the first audiobook PR had to
build something meanwhile, what it built and what changing it would
cost. The owner answers by replacing an entry's "DECISION NEEDED"
with "DECIDED <date>" and the choice, as D17–D24 were recorded.
(D25 is held for the XFER1 bundle-scope question put to the owner
on 2026-11-20, which is still open and isn't touched here.)
*[2026-11-24: D25 is now decided — see its own section above.]*

- **D26 — DECIDED 2026-11-24: no Audiobookshelf-compat bridge;
  Parlour builds a full native audiobook server and its own
  clients.** The owner (2026-11-24): no ABS-compat bridge. Parlour
  builds a full native audiobook server **and** its own clients —
  web and mobile apps. Until those ship he keeps using his current
  ABS client (the iOS app Audiobooth) against his existing ABS
  server. This is option (c). Consequences: X2 is cancelled and
  never built (TODO Phase 5), so Phase 5 is the Jellyfin surface
  only; Phase 10 stays native-only; the owner's ABS server stays
  running until Parlour's own app covers his listening; Phase 12's
  client scope is Parlour's own web UI and mobile apps (see D34),
  with the audio UI spec in `docs/UI-AUDIO-REFERENCE.md`.

  *Question as put (2026-11-23):* **D26 — DECISION NEEDED: Audiobookshelf compatibility, long
  term.** Fact: Parlour has **no** ABS-compat endpoints today.
  Phase 5's X2 was never started, so nothing breaks either way.
  Options: (a) build X2 as a *bridge*, so the ABS phone app works
  against Parlour until Parlour's own iOS app ships, then retire it
  under X3; (b) build X2 and keep it for good, which means tracking
  ABS's API changes indefinitely; (c) never build it: native API
  only, and the owner keeps his ABS server until Parlour's app
  exists. Phase 10 builds no compat surface. If X2 is built, it is
  a view over Phase 10's tables.

- **D27 — DECIDED 2026-11-24: no import from Audiobookshelf.** The
  owner (2026-11-24): no listening-progress import from ABS; he is
  not worried about his ABS progress. AB9 is cancelled and is not
  to be built.

  *Question as put (2026-11-23):* **D27 — DECISION NEEDED: import from the running
  Audiobookshelf.** Should there be a one-off importer, like the
  Emby importer (1.7), that pulls listening progress and finished
  flags from the owner's ABS server so nothing is lost at the
  switch? If yes: match books by relative path (exact, brittle if
  folders differ), by ASIN/ISBN tags (robust, but needs AB6
  metadata), or by title + author (fuzzy, needs a review list).
  Planned as AB9; not started.

- **D28 — DECIDED 2026-11-24: mirror Audiobookshelf's catalog
  model.** The owner (2026-11-24): do what ABS does — series as
  attributes, editions, and folder rules as ABS treats them; where
  AB1 already differs, record the difference as follow-up work in
  the plan doc. What ABS does (checked 2026-11-24): (1) **series**
  are their own records joined to books with a **sequence on the
  link**, so a book can sit in several series (option "attributes"
  above, stored as a join); **authors** are records linked to books;
  **narrators** are a plain list of names on the book. (2)
  **Editions:** none — every folder is its own book, so an m4b and
  an mp3 folder of the same title are **two books**. AB1 already
  behaves this way. (3) **On disk:** a book is a folder, or a single
  audio file in the library root; only the three folders nearest
  the book count — title, then series (when two or more folders sit
  above it), then author; the title folder's name is parsed for an
  ASIN in `[brackets]`, a narrator in `{braces}`, a series sequence
  (`Vol 1 -`, `Book 2 -`, `1.`) and a publish year (`1994 -` or
  `(1994) -`), and a subtitle after ` - ` only when a setting is on
  (off by default); several authors in a folder name split on
  `,` `;` `&` and `and`, accepting `Last, First`; disc subfolders
  are **only** `CD` / `Disc` / `Disk` + 1–3 digits, directly inside
  the book folder. Where AB1/AB2 differ (series folder ignored, no
  title-folder parsing, `Part N` folded as a disc, top-level rather
  than nearest author folder, narrators stored as `people`,
  different author splitting): follow-up list in
  `AUDIOBOOKS-PODCASTS.md`. AB7 is unblocked.

  *Question as put (2026-11-23):* **D28 — DECISION NEEDED: audiobook catalog model (series,
  editions, what a book is).** Already settled by ARCHITECTURE
  §7/§10: books live in the shared catalog. Open within that:
  (1) **series:** a `series` parent item, like TV, where a book sits
  in one series; or series as attributes (name + sequence) where a
  book can sit in several, as ABS does; (2) **editions:** the same
  book in two formats or narrations (an m4b and an mp3 folder) as
  one book with alternatives, or two books; (3) **the on-disk
  rule:** what AB2 builds is "each folder holding audio is one
  book; `CD 1`/`Disc 2`/`Part 3` folders fold into their parent;
  loose root files are one book each" (spec in the plan doc). It
  should be checked against the real library before anything leans
  on it. What AB1 built: no series at all (AB7 waits on this);
  authors/narrators as `people` with roles `author`/`narrator`.

- **D29 — DECIDED 2026-11-24: mirror Audiobookshelf's listening
  progress, mapped onto profiles.** The owner (2026-11-24): per-user
  in ABS's terms, mapped onto Parlour's profiles the way ABS maps
  it to its users; finished rules and Continue Listening as ABS
  presents them. What that means: (1) **Whose:** ABS keeps progress
  per user; ABS has no profiles, and a Parlour profile is the
  person, so ABS's user maps to Parlour's **profile**. AB4's
  per-profile rule stands. (2) **Where:** ABS keeps **one progress
  model for books and podcast episodes** (position, duration,
  finished, finished-at, a hide-from-Continue-Listening flag, last
  update). Parlour mirrors that by keeping audio progress in its own
  table, apart from video's `user_data` (AB4 unchanged), and putting
  podcast-episode progress in the **same** table and shape (POD1),
  plus a hide flag. ABS has no video, so "apart from video" is the
  reading of the mirror rule, not something ABS shows. (3)
  **Finished:** ABS marks an item finished automatically when the
  time remaining drops below a per-library threshold (**default
  10 s**), or at a per-library percentage if one is set (off by
  default); a listener can also mark finished / not finished by
  hand, and un-finishing by hand puts the position back to 0. AB4's
  explicit-only rule becomes ABS's rule (follow-up). (4) **Plays,
  Now Playing, Activity, Continue:** ABS keeps **no play count**;
  it records **listening sessions** server-side with listen time,
  shows admins the open sessions and every session, and gives each
  user their own sessions and listening stats. So a listen does not
  bump `play_count`; listening sessions feed Now Playing (open
  sessions) and the Activity feed (closed ones), and per-profile
  listening stats are kept (CL3). Home gets ABS's book shelves:
  Continue Listening (in progress, not finished, not hidden; a
  listener can hide an item, and the hide clears when its progress
  next changes), Continue Series, Recently Added, Recent Series,
  Discover, Listen Again (finished) and Newest Authors (AB8, AB7).

  *Question as put (2026-11-23):* **D29 — DECISION NEEDED: listening progress — whose, where,
  and when "finished".** (1) **Whose:** the owner wrote "per-user".
  Parlour keeps watch state per *profile* (ARCHITECTURE §2), so
  household members under one login each keep their own place.
  AB4 follows the profile rule. Per login would mean everyone
  under one login shares one position. (2) **Where:** AB4 uses its
  own `book_progress` table, so no Phase 1–9 behaviour moves.
  Folding it into `user_data` would give books Continue Watching,
  the unwatched filter and the export draft for free, but every
  video query would then need a kind filter. Switching is one
  migration. (3) **Finished:** AB4 marks a book finished only when
  a client says so (the web player says so when the last track
  ends). Options: keep it explicit; auto-finish within the last N
  minutes; or a percentage like video's 90 %. (4) Should a listen
  count as a play (`play_count`), show in Now Playing and Activity,
  and feed a Home "Continue listening" rail (AB8)?

- **D30 — DECIDED 2026-11-24: mirror Audiobookshelf's metadata
  handling.** What ABS does: each library has an ordered
  **metadata precedence** list; by default, later sources overwrite
  earlier ones in the order folder structure → audio tags → NFO →
  `desc.txt` / `reader.txt` → OPF → ABS's own `metadata.json`.
  Tags are read from the first track in disc/track order. Online
  **matching is manual** (an admin, per book or a library-wide
  quick match), against Google Books (the default for books), Open
  Library, Audible (regional), Audnexus and others, with covers-only
  sources too; when matching, the admin chooses whether matched
  values overwrite existing ones. **Embedded cover art** is used
  when the folder has no image file. Matched metadata and covers
  are stored in the server's own metadata area by default, with an
  off-by-default setting to store them next to the item. Parlour
  mirrors this in AB6: a per-library precedence list with ABS's
  order (Parlour's own `.parlour.json` sidecar, D14/XFER4, takes
  the place of ABS's `metadata.json` as the last word; ABS's
  `metadata.json` / OPF / `desc.txt` / `reader.txt` are read as
  inputs); manual match against Google Books and Open Library
  first, Audnexus only after its terms are checked (as asked on
  2026-11-23); embedded covers extracted into the artwork cache;
  storing next to the media only under the per-library opt-in
  (XFER5). Ambiguous: ABS's default for library-wide quick match
  (fill gaps vs overwrite) wasn't confirmed; AB6 should check it
  before building quick match.

  *Question as put (2026-11-23):* **D30 — DECISION NEEDED: audiobook metadata sources.** AB2 reads
  file tags only. Beyond tags: Audnexus (Audible-derived data;
  check its terms before depending on it), OpenLibrary (open data,
  thinner for audio editions), Google Books (needs a key), or
  ABS-style sidecar files next to the books (`metadata.json`,
  `desc.txt`, `reader.txt`). Also: should embedded cover art be
  extracted into the artwork cache (AB6), and do provider results
  override tags or only fill gaps?

- **D31 — DECIDED 2026-11-24: mirror Audiobookshelf's podcast
  model.** What ABS does: podcasts live in a **podcast library**;
  **only admins** add podcasts — by searching Apple's (iTunes)
  directory, by RSS URL, or by OPML import (admin-only; OPML export
  exists); there are **no per-user subscriptions** — everyone with
  access to the library sees every podcast in it, and progress is
  per user per episode. So for Parlour: option (a) without the
  per-profile "follow" — admin-managed feeds, episodes stored once,
  access through the existing per-library grants; no
  `subscriptions` table; directory search through Apple's search
  API (no key), not Podcast Index. A per-profile follow / hide list
  (so a show one profile ignores stops showing as current for it)
  has no ABS equivalent — deferred until Jordan asks.

  *Question as put (2026-11-23):* **D31 — DECISION NEEDED: podcast subscriptions — who owns
  them.** (a) Server-wide: an admin adds feeds, episodes are stored
  once, and each profile follows the shows it wants (the Overcast
  feel per person, with one download per episode); (b) fully
  per-profile private subscriptions, where every profile's
  subscribing triggers fetches; (c) any user can add a feed, or only
  admins, or users request and an admin approves (the D11 requests
  pattern). Also: should Parlour search a podcast directory
  (Apple's search API, or Podcast Index, which needs a key), or add
  by URL and OPML only?

- **D32 — DECIDED 2026-11-24: mirror Audiobookshelf's download,
  retention and refresh.** What ABS does: the server
  **downloads** episodes and **plays only downloaded ones** (it is
  not a pass-through to the publisher); per podcast it keeps
  **auto-download** (off by default), a **check schedule** (cron;
  the default is hourly), **max episodes to keep** (0 = keep all,
  the default; when over, the oldest episode is deleted, at most
  one per check, whether or not anyone has heard it) and **max new
  episodes to download per check** (default 3); episodes not
  downloaded can be downloaded by hand from the feed list; a feed's
  schedule turns itself off after 24 failed checks in a row; there
  is no disk cap. Parlour mirrors all of that (POD2/POD3), so the
  "redirect to the enclosure" idea in the plan is dropped. **Where:**
  ABS writes episodes into the podcast's folder **inside the
  library folder**, which must be writable. Parlour's media mounts
  are read-only by design (AGENTS.md), so the mirror is: a podcast
  library's folder is a **writable** folder Parlour owns, set up as
  an explicit ops step (the same pattern as XFER5's sidecar
  opt-in), never a flipped video/book mount. Which disk on sullivan
  holds it is an ops question with no ABS equivalent — deferred
  until Jordan asks; it must be answered before POD3 runs in
  production.

  **Amended 2026-11-27 (owner): the enclosure redirect is allowed.**
  An episode that is **not** downloaded streams by redirecting to its
  enclosure URL, as TODO's POD5 line had it ("or redirect to the
  enclosure if not downloaded"). This amends "plays only downloaded
  ones" for undownloaded episodes only; everything else above
  (download, retention, refresh, the per-show settings) stands. The
  owner accepted these consequences, which POD5's first run raised:
  - a paid feed's tokenised enclosure URL is handed, by the redirect
    itself, to every listener with access to the library;
  - the publisher sees each such listener's IP address;
  - a redirected stream bypasses AB10's audio plan (there is no
    probed file to decide on, and no AAC fallback).

  The enclosure URL still never appears in a log, a job's errors, a
  notice or web UI error text; the redirect's `Location` is the one
  place it leaves the server (POD5, built 2026-11-27).

  *Question as put (2026-11-23):* **D32 — DECISION NEEDED: podcast episode download, retention
  and refresh.** (1) Does the server **download** episode audio
  (offline-proof, costs disk) or only parse the feed and let
  clients stream from the publisher (no disk, but dead hosts mean
  dead episodes and the publisher sees every listener's IP)? Or
  download only on demand or for followed shows? (2) **Retention:**
  keep the newest N per show, delete after every follower has
  finished it, delete after X days, or keep forever? Is there a disk
  cap? (3) **Where:** media mounts are read-only (AGENTS.md), so
  downloads need a writable store of their own, e.g.
  `PARLOUR_PODCAST_DIR` beside the artwork and cache dirs. Which
  disk on sullivan? (4) **Refresh cadence:** a fixed interval (e.g.
  hourly) for all feeds, per-feed, or honouring the feed's TTL?

- **D33 — DECIDED 2026-11-24: mirror Audiobookshelf's offline
  behaviour.** What ABS does: its mobile apps download books and
  episodes for offline listening, and the server stores progress
  pushed from an app as **last update to arrive wins**, keeping the
  client's own `lastUpdate` time as the row's timestamp; the server
  doesn't compare positions or times. So: Parlour's mobile app
  downloads (CL4 goes ahead); AB4's last-write-wins rule stays,
  plus storing the client's timestamp. How an ABS app merges its
  local progress with the server's before pushing was not checked
  (app source not read) — ambiguous; to look at when CL4 is built.
  **Fire TV audio:** no ABS equivalent — deferred until Jordan
  asks (the TV stays streaming-only for video, 2026-11-10). **Tablet:**
  ABS has no separate tablet app; Parlour's phone builds serve
  tablets, and a tablet-specific layout is no ABS equivalent —
  deferred until Jordan asks.

  *Question as put (2026-11-23):* **D33 — DECISION NEEDED: offline downloads in clients, and the
  sync conflict rule.** Do the iOS app, the Android phone and the
  tablet download books and episodes for offline listening? The
  ABS client and Overcast both do. Fire TV is already
  streaming-only for video (2026-11-10 "Clients and publishing"),
  so does that hold for audio? If offline exists, progress recorded
  offline needs a merge rule: last write to reach the server wins
  (what AB4 does today, which is fine while every client is
  online), the newest client timestamp wins, or the furthest
  position wins (safe against stale devices, wrong after a
  deliberate rewind).

- **D34 — DECIDED 2026-11-24 (shape, by D26): Parlour's own web UI
  and mobile apps.** Audiobooks and podcasts live in the **same**
  app, as ABS's app handles both through one library model. Not
  settled, because ABS has nothing to mirror — **no ABS equivalent,
  deferred until Jordan asks:** whether audio shares one app with
  video or ships as a separate audio app (ABS has no video); whether
  audio pulls iOS ahead of Android (D12's order stands meanwhile);
  audio on the Fire Stick (see D33); a separate iPad layout (see
  D33).

  *Question as put (2026-11-23):* **D34 — DECISION NEEDED: client apps' shape and order for
  audio.** (1) One Parlour iOS app with video, audiobooks and
  podcasts, or a separate audio app (Audiobookshelf and Overcast
  are both audio-only apps)? (2) D12 puts iOS after Android. Does
  audio, which the owner wants on iOS, pull an iOS audio app ahead
  of Android? (3) Fire Stick: audio in the planned Android TV
  flavour, or no audio on the TV? (4) Tablet: is the Android build
  enough, or is there also an iPad?

- **D35 — DECIDED 2026-11-24: sync what Audiobookshelf syncs.**
  What ABS keeps on the server, per user: progress and finished
  (D29), the hide-from-Continue-Listening flag, **bookmarks** (per
  book: time + title; ABS has none for podcast episodes yet),
  **listening sessions and stats**, and **playlists** (per user per
  library, ordered; podcast episodes can be in them). **Collections**
  are per library and visible to everyone with access. ABS has
  **no server-side Up Next queue**, and no server-side playback
  speed, sleep timer or skip intervals. So Parlour syncs progress,
  bookmarks (books), sessions + stats (CL3), playlists and
  collections; the queue, speed (per book or per show), sleep timer
  and skip intervals stay **on the device** (POD8's synced queue is
  replaced by playlists). That ABS has no server-side speed is from
  what was read of the server, not the app — medium confidence.
  **Smart Speed / Voice Boost** and other on-device audio
  processing: no ABS equivalent — deferred until Jordan asks.
  Podcast **transcripts** in the player: no ABS equivalent —
  deferred until Jordan asks (POD2 still stores the link).

  *Question as put (2026-11-23):* **D35 — DECISION NEEDED: which listening features sync through
  the server.** The candidates, from the two reference apps:
  playback speed per book or show, bookmarks, sleep timer, skip
  intervals, the Up Next queue and playlists, listening-time
  statistics, and Overcast-style Smart Speed / Voice Boost.
  Overcast does Smart Speed and Voice Boost on the device; doing
  them on the server would cost a transcode per listen. Server-
  synced means it follows the person across devices and needs API +
  schema (CL2/CL3, POD8). Device-only means none. AB1–AB5 sync only
  position and finished.

- **D37 — DECIDED 2026-11-25: users imported without a password
  hash are created locked, and an admin can set their password.**
  Jordan approved option (b) in his own words ("Approve D37(b) and
  D38(b)", 2026-11-25). A bundle may carry users with no password
  hash (D25 keeps hashes optional in the export). Such a user is
  imported with an unusable hash — the account exists with its
  library access and state, but nobody can sign in as them — and a
  new admin "set password" action (built in the XFER3 PR) lets an
  admin give them a working password. Not (a) refusing to create
  them, not (c) a one-time random password shown to the admin, not
  (d) set-password links tied to invites.

  *Question as put (2026-11-24, XFER3 run 1):* **D37 — DECISION
  NEEDED: what happens to users a bundle carries without a
  password hash.** IMPORT-EXPORT.md §12: a hash-less imported user
  can't sign in, and there is no admin password reset today (admin
  user routes are list and rename only). Options: (a) refuse to
  create them; (b) unusable hash plus a new admin "set password";
  (c) a one-time random password shown to the admin; (d)
  set-password links tied to invites. Recommended: (b).

- **D38 — DECIDED 2026-11-25: on import, the bundle's admin
  automatically adopts a pristine bootstrap admin.** Jordan
  approved option (b) in his own words (2026-11-25). A fresh
  install's first admin is a generic bootstrap account; when an
  import brings a user whose username clashes with it and the
  bootstrap admin is untouched (never renamed, no state of its
  own), the imported user takes that account over instead of
  failing as a username conflict. Any other username conflict is
  still reported, never merged (the XFER3 rule stands). Not (a)
  strict-with-an-ops-step, not (c) admin-mapped conflicts onto
  existing accounts.

  *Question as put (2026-11-24, XFER3 run 1):* **D38 — DECISION
  NEEDED: the first-admin username clash on import.**
  IMPORT-EXPORT.md §12: a fresh install's first admin clashes
  with the bundle's username. Options: (a) strict, plus an ops
  step (bootstrap under another name, or rename before import);
  (b) automatically adopt a *pristine* bootstrap admin; (c) the
  admin maps any conflict onto an existing account. Recommended:
  (b).

## 2026-11-25 — Backups are set up in the web UI (XFER8)

- **D39 — DECIDED 2026-11-25: nightly backup setup lives in the web
  UI, as admin settings the owner configures when he wants them.** In
  the owner's words (2026-11-25): he is "not really worried about
  backing things up right now, but more of a option in the webui that
  i can setup later on, like i do with emby". What follows: XFER7's
  env-only config (`PARLOUR_BACKUP_DIR` / `PARLOUR_BACKUP_KEEP`, unset
  = no backups) with a read-only line on Server → General was the
  interim. Backup setup becomes **editable admin settings on Server →
  Import/Export** (XFER8): the destination folder (on/off by whether a
  folder is set), how many to keep, stored server-side. The
  environment variables remain the **bootstrap default** while no
  setting has been saved in the UI. **Hashes stay governed by D14/D25:**
  a nightly backup carries no password or PIN hashes unless the owner
  turns that on himself in that UI, behind the same warning the manual
  export shows; never by default. The decision does not ask for a
  backup to be set up anywhere: the folder stays unset until the owner
  sets it. Built in XFER8; how it reads in detail (a saved blank
  folder is off even with the variable set, a missing folder is saved
  with a warning, hashes need both the queued job and the setting at
  run time) is `docs/IMPORT-EXPORT.md` §16.4 and §16.7, for veto.

## 2026-11-26 — A book's match in the export bundle (AB6)

- **D40 — DECIDED 2026-12-02 (review/fix loop kickoff, as
  recommended): (b) — a book's match and an audiobooks library's
  metadata precedence travel, and the bundle is format version 2.**
  What it settles, as built in the review/fix loop:
  - **(a) The match.** Each matched book carries an optional `match`
    object in `catalog.json`: the sidecar document, provider, id, mode
    and `matched_at`. It comes from `book_sidecars`, D30's server-side
    source of truth. The file fingerprint stays behind, because it
    names the old host's path. So on the new host, a `book.parlour.json`
    found beside the book wins over the imported match, as a changed
    file does under D30. On import the newer `matched_at` wins, and an
    existing match is never removed.
  - **(b) The precedence.** Each audiobooks library carries its
    `metadata_precedence` in `libraries.json`. A library the import
    creates takes it; an existing library keeps its own, since the
    setting has no clock.
  - **(c) D41's flag rides the same bump.** `profiles.allow_explicit`
    travels in `profiles.json`, as D41 named the format-v2 step its
    bundle home.
    *(D45, 2026-12-03: it still travels, but import no longer applies
    it to this server's profiles.)*
  - **(d) Versions.** `format_version` goes from 1 to 2. The writer
    emits 2, and the reader takes 1 and 2. The version is still read
    first (IMPORT-EXPORT.md §3), so a version-3 bundle is refused by
    its number. A version-1 bundle still imports: it simply lacks the
    three fields, and new rows get the defaults (D30's order, explicit
    on). A version-1 bundle that carries any of the three is
    inconsistent.
    *(D36(a), 2026-12-07: version 3 now exists and is read; a version-4
    bundle is the one refused by its number.)*
  - **(e) Not in this bump.** `listening_sessions` and the rest of D36
    stay *Proposed*. So do `livetv_channels`, `livetv_channel_streams`
    and `radio_favourites`, whose own decisions are pending; they are
    not carried. "Decided together with D36 so the format changes
    once" no longer holds: **v2 ships now**, so if D36 is answered yes
    later it needs a further format change (an addition to v2 or a
    version 3).

  *Why:* the recommendation's reasons stand. A match is an admin's
  deliberate work, the same kind of thing D14 carries for video.
  Leaving it behind, option (a), would make a migration lose it
  silently unless `write_sidecars` was on beforehand.

  *Question as put (2026-11-26, AB6):* **D40 — DECISION NEEDED: does
  a book's match, and an audiobooks library's metadata precedence,
  travel in the export bundle?**
  Raised by AB6 (built to D30; `docs/AUDIOBOOKS-PODCASTS.md`,
  "Metadata sources, matching and covers (AB6)";
  `docs/IMPORT-EXPORT.md` §13.15). D14/D25 settled the bundle before
  these existed, and D30 doesn't say. **Nothing is decided by AB6:**
  format v1 is unchanged, and `coverage.rs` lists `book_sidecars` as
  *Proposed* and `libraries.metadata_precedence` as left behind until
  the owner answers.

  *The facts.* An admin's match is kept in the server's own metadata
  area, `book_sidecars` (D30's default). It is the last word in the
  book's merge, so a re-scan keeps it. `book_metadata` (the merged
  book-only fields and a fingerprint) is rebuilt by a scan and stays
  behind either way. On a new host the first scan re-merges every
  book from its local files. So **a match that isn't carried is lost
  on migration**, unless the library had `write_sidecars` on and the
  match was written beside the book as `book.parlour.json`. A video
  fix-match, by contrast, survives because `catalog.json` carries the
  item's values and the video scanner doesn't re-merge them. A
  library's precedence list is an admin's setting, like a library's
  name or paths, which do travel.

  *Options.* (a) Leave both behind (today's state); the ops note is
  "turn on `write_sidecars` for audiobooks libraries before
  migrating". (b) Carry both: each matched book gains an optional
  `match` object in `catalog.json` (the sidecar document, provider,
  id, mode), and each library its `metadata_precedence`. (c) Carry
  only the precedence list. Because XFER2 has shipped, (b) and (c)
  bump the bundle to **format version 2** (§3). If D36 (the audio
  tables) is answered yes as well, both can share one bump.

  *Recommendation:* (b), decided together with D36 so the format
  changes once. A match is an admin's deliberate work, the same kind
  of thing D14 carries for video, and (a) makes migration lose it
  silently unless an opt-in was on beforehand.

## 2026-11-27 — Explicit podcasts per profile (POD5)

- **D41 — DECIDED 2026-11-27 (owner): (a) a per-profile "explicit
  content" flag, on by default**, mirroring Audiobookshelf's per-user
  permission. `profiles.allow_explicit` (migration
  `20261204000000_pod5_explicit_episode_sessions.sql`) is set by an
  admin only (Server → Users → Profiles;
  `PUT /api/v1/admin/profiles/{id}/explicit`); a profile's own
  settings can't change it. With it **off**, a show whose feed marks it
  explicit (`podcasts.explicit`) and all of its episodes — their
  detail, stream, AAC copy, progress and listening reports — answer
  404 to that profile, the same not-found as a show without a grant.
  With it **on** (the default), nothing changes. The column is left
  out of export format v1; its bundle home is the format-v2 step
  (D40). Built in POD5. *(Review/fix loop, 2026-12-02: carried in
  format v2 as `profiles[].allow_explicit`.)*

  *Question as put (2026-11-27, POD5 run 1):* `explicit` is stored on
  a show, but nothing decided how it limits a profile. Options: (a) a
  per-profile "explicit content" flag like ABS's, default on (a
  migration); (b) a grant with any `max_rating` hides explicit shows
  (no migration); (c) no filter, `explicit` only reported. Recommended
  (a). The brief's idea of tying explicit shows to a grant's
  `max_rating` is superseded by this decision. (`library_access.
  max_rating` itself is stored but not enforced anywhere — a known gap
  outside POD5, noted for the review loop. *Enforced since the
  review/fix loop, 2026-12-02, for video ratings only; the rule is a
  reading in TODO.md, "Review/fix loop".*)

## 2026-11-29 — Live TV, watch-live only (Phase 13)

- **D42 — DECIDED 2026-11-29 (owner): Live TV is in scope, watch-live
  only.** It is the owner's own call, raised in the main chat,
  not a question an agent put. It **reverses** two recorded non-goals:
  D13's list ("Explicit non-goals: Premiere/paywall, Live TV, …") and
  ARCHITECTURE §11's "Explicitly not planned: … Live TV / DVR …".
  What it settles:
  - **(a) In scope.** Live TV becomes Phase 13 (TODO.md). It sits
    after Phase 12 and before the full review pass, so the review
    covers it. The iOS deployment gate does not block it.
  - **(b) Native M3U is the primary path.** Full M3U support inside
    Parlour: playlist import and refresh, and channel management with
    feature depth comparable to Dispatcharr. It is not a Dispatcharr
    front-end; the owner doesn't really use Dispatcharr. **Dispatcharr
    and/or HDHomeRun** are optional extra inputs, never required.
  - **(c) Channel selection is optional.** The admin may carry a whole
    playlist, or choose which of its channels to carry.
  - **(d) EPG.** XMLTV guide data is matched to channels, with a guide
    in the client.
  - **(e) DVR is decided out.** Live TV is watch-live only: no
    recording, no DVR, no timeshift storage. Anything worth keeping is
    acquired through the indexers (Prowlarr and the *arr apps), so
    recording would add nothing.
  - **(f) Admin-configured.** Live TV sources are set up by the admin
    when they are wanted. Nothing is auto-discovered or auto-enabled.

  Two questions are **not** settled by D42. LTV0 recorded them as
  DECISION NEEDED: (1) playlist and guide refresh behaviour, and
  (2) the live-stream playback path, direct or server-proxied. The
  owner answered both on 2026-12-01: they are **D43** and **D44**
  below. The options and trade-offs as put are in TODO.md, Phase 13,
  readings 1–2. D40 stays open and is untouched by this entry.

  *Question as put (owner, main chat, 2026-11-29):* no question was
  put. These are the owner's own words.
  - 07:02 EST: "i want to add live tv support via m3u and to have full
    featured options like dispatcharr and also have options for
    external support for options like dispatcharr and/or home run, but
    i don't really use dispatcharr and i would like to have full m3u
    support inside parlour with channel selection if i want as
    optional and support for the guide EPG".
  - 07:05 EST, on recording: "i don't really need dvr recording,
    eveything is setup with indexers, livetv options available for
    when i want to set it up".

## 2026-12-01 — Live TV refresh and the live playback path (Phase 13)

- **D43 — DECIDED 2026-12-01 (owner): playlist and guide refresh.**
  It answers TODO.md, Phase 13, reading 1 (LTV0's DECISION NEEDED).
  Its five parts:
  - **(a) Cadence.** Each source has its own cron schedule, run on
    the existing tick (option (i), as podcasts have it), plus a
    "refresh now". The **EPG guide refresh defaults to daily** (the
    owner's word). The playlist refresh defaults to daily too.
  - **(b) What makes an entry "the same" across refreshes.** Option
    (iv): `tvg-id` when present, else the name within its group, with
    the URL as the second match.
  - **(c) New entries.** Option (ii): they follow the source's mode.
    `all` carries them; `chosen` lists them as new and unpicked.
  - **(d) Removed entries.** Option (ii): mark them unavailable and
    keep the channel's number, name, guide link and pick; bring them
    back if they return. There is no auto-delete, so (iii)'s
    clean-up after N days is not taken up. In every case a failed or
    empty fetch removes nothing.
  - **(e) A channel's URL changes mid-view.** Option (i): the running
    viewer is left alone. The new URL applies from the next start or
    reconnect.

  Built in LTV3 (playlists) and LTV5 (guides). LTV1 gives the schema
  its shape. LTV1 chose the time of day for "daily", which D43
  doesn't fix: 09:00 UTC for playlists and 09:30 UTC for guides
  (TODO.md Phase 13, LTV1's readings, for veto).

- **D44 — DECIDED 2026-12-01 (owner): the live-stream playback path
  is a server-side proxied remux.** It answers TODO.md, Phase 13,
  reading 2 (LTV0's DECISION NEEDED) with planning option **(c)**.
  The server handles the stream end to end: `ffmpeg -c copy` from
  the channel into a live, sliding-window HLS stream, one per
  channel, shared by its viewers and served under a channel token.
  Clients get HLS. **The first build has no direct path:** option
  (a) is not taken, and the per-client direct option (d) is not
  taken up. Built in LTV6, as its "If D44 is proxied" part says.

  *Question as put (LTV0, 2026-11-30):* readings 1 and 2 of TODO.md
  Phase 13 gave the options, trade-offs and recommendations. The
  recommendations were (a)(i), (b)(iv), (c)(ii), (d)(ii) and (e)(i)
  for D43, with the default numbers left to the owner, and (c) for
  D44, with (d) left open.

  *Answer (owner, main chat, 2026-12-01 06:16 EST), verbatim:* "not
  sure on what good defaults are, I would think epg guide refresh
  would be good at daily and for live streams, server side should
  handle this all and make it easy to stream to the client side".

## 2026-12-03 — Parental controls are local settings

- **D45 — DECIDED (operator): parental controls are off until enabled here.**
  New library grants have no video rating cap, including for unrated titles.
  New profiles allow explicit podcasts. Only a deliberately set cap fails
  closed on unrated content. Bundles record the source policy, but importing
  them neither sets nor clears the destination's restrictions (qualifies D40).
  To enable a restriction after import, set the cap through the admin grant
  API or turn off explicit shows in Server → Users. This does not grant
  access to unshared libraries or remove credentials: new profiles have no
  PIN by default, and D37 still protects previously PIN-locked profiles.

## 2026-12-07 — Listening progress in the export bundle

- **D36(a) — DECIDED 2026-12-07 (owner): `book_progress` travels in
  format v3.** Following the evaluated design in
  `docs/REVIEW-2026-12-03.md` ("D36 — evaluated, not decided", part
  (a)) and the proposal in `docs/IMPORT-EXPORT.md` §9. What it
  settles:
  - **(a) Shape.** Each profile's group in `user_data.json` gains two
    lists beside `items`: `books` (a book's rows, the book named by
    library + `stable_key`, as `user_data` names items) and `episodes`
    (a podcast episode's rows, named by its show's library + feed URL
    and its own `guid`, because shows and episodes stay behind). Each
    entry carries every column of the row: position, duration,
    finished and when, last listened, created and updated, and AB11's
    `hidden` and `client_updated_at`. IMPORT-EXPORT.md §5.6.
  - **(b) Version.** `format_version` goes from 2 to 3. The writer
    emits 3; the reader takes 1 to 3. A version-1 or version-2 bundle
    that carries either list is inconsistent, as D40 made its fields.
  - **(c) Import.** Rows resolve by those names on the importing
    server, never by the old server's ids. A row that can't be
    resolved is counted as skipped and named in a note, never
    attached to another book or episode. When both sides have a row,
    the newer wins by `client_updated_at`, else `updated_at` (CL4's
    replay rule; D40's newer-wins shape for a match). A written row
    keeps that clock as `client_updated_at` and takes the importing
    server's time as `updated_at`, the CL2 sync cursor, so apps
    already synced there see it. A re-import changes nothing. §9.1,
    §12.
  - **(d) Scope.** `book_chapters` stays behind (a scan rebuilds it).
    `listening_sessions` stays *Proposed*: the review named it the
    part to cut, and this decision cut it. `device_tokens` and
    `sync_tombstones` never travel (§8, unchanged).
  - **Still open: D36(b)**, whether sign-in IPs are stripped from the
    Activity rows a bundle carries (the review recommends stripping on
    export, comparing without `detail.ip` on import). Activity is
    exported verbatim until it is answered.
    *(Recorded 2026-12-12 as decided by the owner on 2026-12-07:
    strip on export, keep locally. See D36(b) below.)*

  *Why:* a host move kept every video's watch state and lost every
  audiobook position, finished flag and episode's progress, the loss
  a listener notices first. Books and episodes already have stable
  names, so the rows can travel without database ids.

## 2026-12-12 — Open questions answered: streaming, recommendations, Podcasting 2.0, mobile

The owner answered eighteen open questions in five rounds of
multiple-choice questions in an agent session, 2026-12-12, about
01:07–01:10 UTC. They came from `docs/STREAMING.md` §7 (Q-S1–Q-S4),
`docs/RECOMMENDATIONS.md` §10 (Q-R1–Q-R3) and
`docs/REVIEW-2026-12-11.md` §9 (DN-1–DN-12). Each entry quotes the
question and the chosen option's text as they were put. The owner
took the option marked recommended every time. Q-S3, a question of
fact, had none.

- **D36(b) — DECIDED 2026-12-07 (owner), recorded 2026-12-12:
  sign-in IPs stay on the server and are stripped from what a bundle
  carries.** Export bundles and nightly backups drop `detail.ip`
  from `auth.login` Activity rows. The event, the actor and the time
  still travel. The local Activity row keeps its IP; how long it is
  kept is a separate question, not settled here. Import compares
  Activity rows without `detail.ip`, so a stripped bundle imported
  over a server that still holds the unstripped row adds no second
  copy (`docs/REVIEW-2026-12-03.md`, D36 (b)). Built 2026-12-24
  (REVIEW-2026-12-11 M8). Bundles written before then still hold IPs.

  *Recorded from:* the owner's feature rundown of 2026-12-11, which
  gives it as decided by the owner on 2026-12-07.
  *Question as put (DN-1):* "Your feature rundown records D36(b) as
  decided on 2026-12-07: sign-in IP addresses are kept on the server
  but stripped from export bundles and nightly backups. DECISIONS.md
  still shows it open, and exports currently include the IPs. Record
  it in DECISIONS.md as decided?" Options: record it; it's still
  open; keep IPs in exports. *Answer:* "Yes, record it" ("Adds the
  D36(b) entry (strip IPs on export, keep them locally) so the strip
  can be built.").

- **D46 — DECIDED 2026-12-12 (owner): no quality controls
  anywhere; the per-profile remote bitrate cap goes (amends D8).**
  Quality is always chosen on the fly. The player's adaptive bitrate
  logic picks each segment's rung from measured throughput, the
  buffer and the device, and no client offers a quality or bitrate
  option. This removes the one user control D8 kept ("the only user
  control is the per-profile remote cap that already exists", in
  TODO.md's D8 line):
  - the box in Settings → Playback;
  - the cap as an input to the plan (T2, T6);
  - the over-cap warning (`crates/server/src/playback.rs:1039-1045`).

  In its place the server shares its upload bandwidth across remote
  streams by itself: an **uplink budget** (STREAMING.md §5 item 3).
  Its total comes from one admin setting for total upload, or is
  measured; the build proposes which. The stored column
  (`profiles.remote_bitrate_cap_kbps`) and its bundle field
  (`preferences.remote_bitrate_cap_kbps`, IMPORT-EXPORT.md §5.3)
  retire in the same PR, which says how older bundles are read. The
  rest of D8 stands.

  *Owner's words (the same agent session, 2026-12-12):* "I don't
  want to have any options to select quality. The quality will be
  always be selected on the fly. Based on the network speed and
  parameters like that."
  *Question as put (Q-S1):* "Streaming quality: decision D8 kept one
  manual control, a per-profile "remote bitrate cap" (a kbps box in
  Settings → Playback, which has no effect on the web today). You
  want quality always chosen automatically. What should happen to
  that cap?" Options: remove it; an admin-only per-user limit; keep
  as is. *Answer:* "Remove it" ("No quality controls anywhere. The
  server instead shares its upload bandwidth automatically across
  remote streams (one admin setting for total upload, or measured).
  Amends D8.").

  *Partly built 2026-12-12, in PR #84 with T19 and T20, at the
  owner's word.* T19 made the warning reachable: the network became
  the server's call, so a profile with a cap set would have seen it
  from a tailnet or public address. So the user-facing part came
  forward from T6:
  - The Settings → Playback box is gone.
  - `decide()` no longer takes the cap, or the network it applied
    to. `RemoteBandwidth` is no longer a plan reason.
  - The warning went from both places it showed: playback-info's
    `warnings`, and Now Playing's reason line.

  The stored column, the profile API's field and the bundle field
  stay for T6, which still lists them. Retiring them drops a column
  and changes the bundle format, which is more than the question
  asked. Until then a cap already set is kept, travels in bundles as
  before, and nothing acts on it.
  *Question as put:* "Should I move D46's removal of the remote
  bitrate cap box in Settings, and its "over the profile's remote
  bitrate cap" warning, into a small PR of its own once #84 merges?
  Since T19, that warning can appear for profiles that still have a
  cap set, when they play from Tailscale or public addresses.
  Otherwise both stay until T6 in Stage C." *Answer:* "We can add
  these to PR 84".

  *Confirmed 2026-12-13 (owner): the rest waits for T6.* The column,
  the profile API's field and the bundle field retire with T6's
  uplink budget, as above.
  *Question as put:* "Should the stored remote-cap column, its API
  field and its bundle field go now (a migration plus bundle format
  v4), or with T6? Until you say, they stay for T6." *Answer:* "T6".

- **D47 — DECIDED 2026-12-12 (owner): the image ships Debian 13's
  FFmpeg and the GPU drivers.** The runtime image moves from
  `debian:bookworm-slim` (FFmpeg 5.1) to Debian 13 (FFmpeg 7.1).
  The Intel and AMD VA-API drivers and Intel's oneVPL runtime are
  installed in it. NVIDIA comes through the NVIDIA Container Toolkit
  on the host, which supplies the driver at run time. Debian ships
  the security fixes. Not a static build, and not Jellyfin's FFmpeg
  fork (AGENTS.md's clean-room rule). As STREAMING.md S-5 plans, a
  GPU is opt-in per install in compose, and an install without one
  keeps working on software.
  *Question as put (Q-S2):* "Which FFmpeg should the Parlour Docker
  image ship for transcoding? Today it's Debian 12's FFmpeg 5.1 with
  no GPU drivers installed: it can't use newer Intel Quick Sync, and
  has no Intel/AMD VA-API drivers." Options: Debian 13 plus drivers;
  a static GPL build; Jellyfin's FFmpeg fork. *Answer:* "Debian 13 +
  drivers" ("Distro-maintained FFmpeg 7.1 plus Intel/AMD VA-API
  drivers and Intel's oneVPL runtime; NVIDIA through the container
  toolkit. Debian ships the security fixes.").

- **D48 — DECIDED 2026-12-12 (owner): NVENC is the first hardware
  encoder built; every vendor is supported in the end.** Sullivan
  has a consumer NVIDIA GeForce card. Stage C (STREAMING.md §6)
  builds NVENC first, then VA-API (Intel and AMD on Linux), then
  Intel Quick Sync through oneVPL. Software encoding comes before
  all of them (Stage B) and stays the last resort. This sets the
  build order only. When several backends pass the startup probe,
  the runtime preference stays as ARCHITECTURE.md gives it (NVENC →
  QSV → VAAPI → software). Admission control (T11) counts against
  the GeForce session cap: 12 per system on current drivers, fewer
  on older ones, probed rather than assumed. R6 still owes the exact
  card and a concurrent-encode benchmark.
  *Question as put (Q-S3):* "What graphics hardware does sullivan
  (the production server) have? Every vendor will be supported in
  the end; this only sets which hardware encoder gets built first."
  Options: NVIDIA GeForce; an NVIDIA workstation card; Intel
  graphics only; AMD graphics. *Answer:* "NVIDIA GeForce".

- **D49 — DECIDED 2026-12-12 (owner): what gets built next.**
  Streaming comes first, in STREAMING.md §6's stages:
  1. Stage 0 and Stage A, neither of which needs a GPU.
     - Stage 0: clean shutdown and the job reset; the
       trusted-proxy list (D59).
     - Stage A: the remux fixes; the audio-only transcode;
       device-reported capabilities (D60); hls.js recovery and QoE
       logging.
  2. Stage B: software transcoding on the segment model. It covers
     the ladder table, the full VOD playlist, the segment cache and
     D47's new image.
  3. Stages C and D: NVENC and the other GPUs (D48), admission
     control and the full adaptive ladder.
  4. Then recommendations (RECOMMENDATIONS.md, D50) and the mobile
     app (D56).

  This answers DN-9: the mobile audio app does not start now. Stage
  E (pre-transcode, tone mapping, burn-in, the HEVC ladder,
  trickplay) is not placed by this answer. Nor is Podcasting 2.0's
  place among the streaming stages. D51 sets its own order, and the
  owner declined to park it.
  *Question as put (Q-S4, with DN-9):* "What should be built next?
  Streaming stages 0 and A need no GPU: fix the shutdown/job bugs,
  fix the repackaging path, convert unsupported audio (DTS, TrueHD)
  to AAC, and have each browser report what it can really play."
  Options: streaming 0+A first; recommendations first; the mobile
  audio app first; alternate them. *Answer:* "Streaming 0+A first"
  ("Fixes most of what web viewers hit today; then software
  transcoding, then GPU + full adaptive streaming. Recommendations
  and the mobile app follow.").

- **D50 — DECIDED 2026-12-12 (owner): recommendations take explicit
  feedback, keep profiles strictly separate, and keep D10 for v1.**
  - **(a) Feedback.** Thumbs up and thumbs down on item pages and
    tiles, plus "Not interested". "Not interested" hides a title
    from that profile's recommendations for good. All three feed
    REC2's interest scores beside viewing. RECOMMENDATIONS.md §3.1
    proposes the weights (+3, −5, and −5 with the title excluded),
    and the build tunes them.
  - **(b) Profiles strictly separate.** Each profile's rows come
    only from its own activity, as REC2 says. There is no household
    row, opt-in or not, because it would show one profile's viewing
    to the others.
  - **(c) D10 stands for v1.** Content-based plus TMDB's
    recommendation and similar edges, scored in SQL per profile, and
    learning from each profile's own history with decay. No
    collaborative filtering and no ML. RECOMMENDATIONS.md §9's ideas
    stay parked.

  *Questions as put:*
  - (Q-R1) "For the personalised "Netflix-style" recommendation
    rows: should viewers be able to give explicit feedback on
    titles? Today only viewing history exists; the plan already
    scores a "dismissed" signal, but no button produces one."
    Options: thumbs plus "Not interested"; "Not interested" only; no
    buttons. *Answer:* "Thumbs + Not interested" ("Thumbs up / down
    on item pages and tiles, plus "Not interested" to hide a title
    from recommendations for good.").
  - (Q-R2) "Should recommendations ever use what OTHER profiles on
    the server watch (e.g. a "Popular in this household" row)? That
    would show one profile's viewing to the others, e.g. partners
    seeing each other's titles, or kids seeing adults'
    (rating-filtered)." Options: strictly separate; an opt-in
    household row. *Answer:* "Strictly separate" ("Each profile's
    rows come only from its own activity, as the REC2 plan says.").
  - (Q-R3) "Your decision D10 (2026-11-11) says recommendations are
    content-based with no machine learning, because collaborative
    filtering can't learn from 2–10 users. "Netflix-style" would
    then mean Netflix's rows, explanations and thumbs, driven by
    each profile's own taste, which adapts as it watches. Keep D10
    for v1?" Options: keep D10; also design an ML v2 now. *Answer:*
    "Keep D10" ("Content-based + TMDB's recommendation edges, per
    profile, learning from each profile's own history with decay. ML
    ideas parked for later.").

- **D51 — DECIDED 2026-12-12 (owner): Podcasting 2.0 is built, in
  this order.**
  1. **Parse and store** (P2.0-0, P2.0-1):
     - match `podcast:*` elements by namespace URI, keeping the
       bare-prefix fallback;
     - keep the elements not yet parsed (`ns_extra`), so later tags
       can be filled in from stored data;
     - add the private-address guard (REVIEW-2026-12-11 L3) before
       the server fetches more publisher URLs;
     - store transcript, chapters, value, funding and guid, and
       serve them in the API.
  2. **Transcripts and search** (P2.0-2). The server fetches and
     normalises transcripts, and the web player shows them.
     Transcript search finds the episode that mentioned something.
  3. **Funding** (P2.0-3): "Support this show" links, under D52. The
     rundown's P2.0-3 also lists chapters in the players and person
     credits. The question didn't name them, so they keep the
     rundown's place as a plan.
  4. **Payments** (P2.0-4): boosts and streaming sats, with the
     mobile app (D53, D54).

  The rundown's P2.0-5, the long tail (liveItem, alternateEnclosure,
  socialInteract, location), is not ordered here.
  *Question as put (DN-2):* "Podcasting 2.0 (the podcast:
  namespace: transcripts, chapters, funding links, value-for-value
  payments) is a proposal in your rundown. Suggested order: first
  parse the namespace properly and store its data, then
  transcripts + transcript search as the first visible feature,
  then funding links, then payments. Accept that order?" Options:
  that order; payments sooner; park it for now. *Answer:* "Yes, that
  order" ("Namespace parsing and storage first, then transcripts and
  search, then funding, then payments (with the mobile app).").

- **D52 — DECIDED 2026-12-12 (owner): API answers may carry two
  kinds of publisher address (amends POD5's rule).** Podcasting 2.0
  funding links (https only) and Lightning recipients may appear in
  API answers. The recipients are a value block's `node` and
  `lnaddress` entries. Both exist to be shown to listeners. Every
  other publisher address stays out of answers under POD5, and the
  server keeps fetching those itself: feed, enclosure, chapter,
  transcript and artwork URLs.
  *Question as put (DN-5):* "A podcast rule (POD5) keeps
  publisher-controlled addresses out of API answers; the server
  fetches things itself instead. But Podcasting 2.0's funding links
  ("Support this show") and Lightning payment addresses exist to be
  shown to listeners. Allow those two kinds in API answers?"
  Options: allow both; funding links only; neither. *Answer:*
  "Allow both" ("https funding links and Lightning recipients may
  appear in answers; every other publisher address stays hidden
  under POD5.").

- **D53 — DECIDED 2026-12-12 (owner): payments use Nostr Wallet
  Connect in the mobile app only; no web wallet in the first cut;
  no server wallet.** Each listener connects their own wallet over
  NWC (NIP-47), so Parlour never holds funds or keys.
  - The connection string lives in the phone's secure storage
    (Keychain or Keystore). It is never synced or exported.
  - A `node` recipient is paid by keysend where the wallet supports
    it. An `lnaddress` recipient is paid by LNURL-pay and NWC's
    `pay_invoice`.
  - The web gets no wallet in the first cut: a connection string in
    browser storage is one script injection away from being spent.
  - A server-side wallet is rejected on the record: custody of
    household money, security, and regulatory exposure.

  The plan's further details are not part of this answer:
  per-recipient failure reports, boosts first, and streaming sats off by
  default, batched and under a monthly cap (rundown P2.0-4,
  REVIEW-2026-12-11 §6.5).
  *Question as put (DN-3):* "For Podcasting 2.0 payments (boosts and
  streaming sats over Lightning), which wallet model? Nostr Wallet
  Connect (NIP-47) lets each listener connect their own wallet, so
  Parlour never holds funds or keys; Lightning-address recipients
  use LNURL-pay alongside it." Options: NWC in the mobile app only;
  NWC in mobile and web; a server-side wallet. *Answer:* "NWC in
  mobile app only" ("The wallet connection lives in the phone's
  secure storage; no web wallet in the first cut (a connection
  string in a browser is one script-injection away from being
  spent).").

- **D54 — DECIDED 2026-12-12 (owner): the server keeps each
  profile's payment history, and it travels.** Once payments exist,
  the server records each profile's boosts and streaming sats as
  the client reports them, amounts and boost messages included
  (REVIEW-2026-12-11 §6.3 sketches the table). Like listening
  history, it syncs across the profile's devices and travels in
  export bundles and nightly backups. Carrying it is a bundle format
  bump, as D40 and D36(a) made theirs. No keys, invoices, preimages
  or balances are ever stored.
  *Question as put (DN-4):* "If Podcasting 2.0 payments are built:
  should the server keep each profile's boost / streaming-sats
  history (amounts and boost messages), and should it travel in
  export bundles and backups?" Options: keep it and export it; keep
  it but don't export it; don't keep history. *Answer:* "Keep it,
  and export it" ("Per-profile history, like listening history: it
  syncs across the profile's devices and moves with the server.").

- **D55 — DECIDED 2026-12-12 (owner): Whisper is piloted after
  publisher transcripts ship.** Once P2.0-2 is built, a pilot runs
  whisper.cpp:
  - opt-in for one show;
  - as a job kind that runs one at a time;
  - measuring the time per audio hour on sullivan's GPU.

  Its transcripts go in the same table, marked as generated
  (`source = 'whisper'`). Going past the pilot is a new decision,
  made on those numbers.
  *Replaced 2026-12-24 by D137: no Whisper.*
  *Question as put (DN-6):* "Whisper (a local speech-to-text model)
  could generate transcripts for podcast episodes whose feed has
  none. It is CPU/GPU-heavy and a big new dependency. When should it
  be built?" Options: a pilot after transcripts; build it with
  transcripts; no Whisper. *Answer:* "Pilot after transcripts"
  ("Once feed transcripts and search ship, pilot it (whisper.cpp)
  opt-in for one show, one job at a time, and measure speed on
  sullivan's GPU before going further.").

- **D56 — DECIDED 2026-12-12 (owner): the phone apps are Kotlin
  Multiplatform with shared screens (option B), behind a two-week
  spike.** Option B shares the logic and the screens (Compose
  Multiplatform) across Android and iOS. A two-week spike comes
  first, with go/no-go checks:
  - from the question: iOS playback, background audio, lock-screen
    controls, and the CarPlay / Android Auto path;
  - from REVIEW-2026-12-11 §7.5: Home and the audiobook player on
    both phones, scroll performance on the oldest iPhone in the
    household, and VoiceOver on Home and the player.

  The spike reports on all of them. If it fails, the apps fall back
  to option A: the same shared Kotlin logic with native screens
  (SwiftUI on iOS, Compose on Android). §7.5 suggests that a failure
  on iOS alone means A for iOS only; the spike's report proposes
  whether that holds. Some seams are native in either option: the
  video surface, background downloads, secure storage and the rest
  of §7.5's list.

  As the owner's rundown (§10, 2026-12-11) says, KMP replaces the
  old plan (Kotlin Android Phase 3, Swift iOS Phase 6 last) and
  collapses Phases 3 and 6 into one phase. It changes the shape of
  the mobile phase, not its place in line. D12's web-first order
  stands, and Fire TV stays an Android flavour (N8). The spike runs
  when the mobile app's turn comes (D49).
  *Question as put (DN-7):* "Mobile app approach with Kotlin
  Multiplatform: option A shares the logic in Kotlin but builds
  native screens (SwiftUI on iOS, Compose on Android); option B also
  shares the screens with Compose Multiplatform. Which?" Options: B
  after a two-week spike; A, native screens; decide later.
  *Answer:* "B, after a 2-week spike" ("Try shared UI for two weeks
  with go/no-go checks (iOS playback, background audio, lock-screen
  controls, CarPlay/Android Auto path). Fall back to A if it
  fails.").

- **D57 — DECIDED 2026-12-12 (owner): apps switch profiles with a
  "Who's watching?" picker.** A device has one sign-in per account.
  The app's profile picker re-pins that sign-in to the chosen
  profile, and a protected profile needs its PIN. PIN checks are
  rate-limited. If the limit sits in the PIN check the web and the
  apps share, it also closes REVIEW-2026-12-11 M10 (PINs can be
  guessed without limit). The profile list and select routes open to
  device tokens for this. Device tokens stay hashed, revocable and
  never admin (Phase 12).
  *Question as put (DN-8):* "On a shared phone or TV, how should the
  mobile app handle multiple profiles? Today a device sign-in is
  pinned to a single profile." Options: a "Who's watching?" switch;
  one sign-in per profile. *Answer:* ""Who's watching?" switch"
  ("One device sign-in per account, and a Netflix-style profile
  picker that re-pins the device to the chosen profile, PIN required
  for protected profiles (with PIN rate limiting).").

- **D58 — DECIDED 2026-12-12 (owner): the streaming cache has a size
  budget and a free-space floor.** One budget covers everything
  playback writes to disk: remux output, transcoded segments, audio
  copies and extracted subtitles. An admin setting sets its size, 50
  GB by default. Eviction takes the least recently used first and
  keeps partially-watched titles (D9's pinning). It also starts
  whenever free space on the cache's disk drops below 10%, whatever
  the size. It applies to today's remux cache, which has no bound
  (REVIEW-2026-12-11 H2), and to D9's segment cache once built. One
  cache manager serves both (STREAMING.md §5 item 5).
  *Question as put (DN-10):* "The streaming cache (repackaged and
  transcoded segments, audio copies, extracted subtitles) needs a
  disk budget with automatic eviction (least recently used first,
  keeping partially-watched titles). How should the budget work?"
  Options: a size plus a free-space floor; a fixed size only; free
  space only. *Answer:* "Size + free-space floor" ("An admin setting
  for the cache size (default 50 GB), and eviction also starts
  whenever the disk's free space drops below 10%.").

- **D59 — DECIDED 2026-12-12 (owner): the client's address comes
  from `X-Forwarded-For` only through listed proxies.** An admin
  lists the trusted proxies (addresses or ranges). When a request's
  peer is on the list, the client's address is the rightmost
  address in `X-Forwarded-For` that isn't itself a listed proxy, as
  the 2026-12-03 review's M1 recommends. Forwarded headers from
  anyone else are ignored, so a client can't fake its address. That
  address feeds four things:
  - the login rate limiter;
  - `sessions.ip`;
  - the Activity IP;
  - home-versus-remote detection, which automatic quality and the
    uplink budget (D46) use.

  With an empty list, nothing changes from today. The build proposes
  where the list is set: the environment or an admin page.
  *Built 2026-12-12 (T19):*
  - **The list is set in the environment:** `PARLOUR_TRUSTED_PROXIES`,
    not an admin page. It holds addresses or CIDR ranges, separated by
    commas or spaces. A bad entry stops startup and names itself. A
    `/0` range is refused, since it would believe every client's own
    `X-Forwarded-For`. It's an environment setting because it describes
    the deployment (where the proxy sits) rather than a preference.
    Getting it wrong is also easier to undo there: with an admin page,
    a bad list could lock the admin out of the page that fixes it.
  - **Which route a request came by is decided on the server.** It
    looks only at the client's address. Tailscale's ranges
    (`100.64.0.0/10`, `fd7a:115c:a1e0::/48`) are the tailnet. Private,
    loopback and link-local addresses, plus IPv6 unique-local, are the
    LAN, and everything else is public. The ranges are built in, not
    settings. The four playback-info routes (video, live TV,
    audiobooks, podcasts) ignore a `network` parameter, and the web no
    longer sends one.
  - **Caveat:** a device on the home Wi-Fi that talks to Parlour over
    Tailscale has a tailnet address, so it counts as tailnet, not LAN.
    The address can't tell those apart. Use the server's LAN name at
    home to be counted as LAN.
  - **Now Playing hides the unverified forwarded address once the list
    is set.** The card's IP is then the client's real address, so the
    proxy's unverified first hop (UI3) would only repeat it or be a
    spoof. With an empty list it is still shown, as before.
  *Question as put (DN-11):* "Behind your reverse proxy, Parlour
  sees every request as coming from the proxy. So login rate
  limiting, sign-in logs and home-vs-remote detection (needed for
  automatic streaming quality and the upload budget) are all wrong.
  Add a "trusted proxy" setting so Parlour reads the real client
  address from X-Forwarded-For only when the request comes from a
  listed proxy?" Options: a trusted proxy list; trust any forwarded
  header; leave as is. *Answer:* "Trusted proxy list" ("An admin
  lists the proxy addresses (e.g. the princess reverse proxy);
  forwarded headers from anyone else are ignored, so clients can't
  fake their address.").

- **D60 — DECIDED 2026-12-12 (owner): devices report what they can
  play.** When playback starts, the client sends its own
  capabilities. A browser tests its real codec, profile and HDR
  support (MediaSource and MediaCapabilities), and an app reports
  from the OS. The decision engine plans from that report. The
  static tables stay only as the fallback for a client that reports
  nothing: `WEB_CAPS` and `NATIVE_CAPS`
  (`crates/playback/src/lib.rs:49`, `:59`). This answers
  REVIEW-2026-12-11 M3 and DN-12. It is part of Stage A (D49).
  *Question as put (DN-12):* "How should Parlour know what each
  device can play? Today it uses one fixed codec table for all
  browsers and one for all apps, which is why some files fail
  silently in some browsers." Options: the device reports it; better
  fixed tables. *Answer:* "Device reports it" ("Browsers test their
  real codec/HDR support (MediaSource / MediaCapabilities) and apps
  report from the OS when playback starts; fixed tables stay only as
  a fallback.").

## 2026-12-12 — The remux path (T20)

These were set by the assistant while building T20. They are
recorded here so that the remux's tests and later stages can rely on
them. The owner can change any of them with a word.

- **D61 Remux limits, failures, the finished playlist and the player's HLS:**
  - **At most three video remuxes run at once.** This is
    `playback::MAX_REMUXES`, a fixed number, not a setting.
    - A remux is a stream copy, so it costs disk reads and writes,
      not CPU.
    - Three covers a household's evening. A fourth waits for a slot
      and says so (`remux_queued`) rather than being refused.
    - It isn't a quality control (D46). If remuxes ever share a
      budget with transcodes, Stage C's admission control (T11)
      takes its place.
  - **A failed remux stays failed until its file changes** (a new
    size or mtime) **or the server restarts.** This is the rule AB10
    set for audio copies. The player says "This video could not be
    prepared for the browser." and offers "Try again".
  - **A finished remux keeps FFmpeg's playlist type.** T20 asked for
    an event playlist that "ends as `vod`". The finished playlist
    stays `EVENT`, ending with `#EXT-X-ENDLIST`, rather than being
    rewritten as `VOD`. In RFC 8216, `#EXT-X-ENDLIST` means no
    segment will be added, so the playlist is complete either way.
    The rewrite would be a second writer of a file a player may be
    reading. hls.js treats the playlist as not live once it ends,
    whatever its type: its parser sets `live = false` at
    `#EXT-X-ENDLIST` (1.7.4, `src/loader/m3u8-parser.ts`). Safari's
    handling is untested here, like M4's `hvc1`.
  - **The VOD player uses hls.js wherever the browser has Media
    Source Extensions,** as the live TV and radio players already
    did. The browser's own HLS is used only without MSE (iPhones
    before iOS 17.1).
    - Chromium claims native HLS now, and its player can't play a
      playlist that is still growing.
    - Desktop Safari and iOS 17.1+ move from native HLS to hls.js
      for remuxes. M4's Safari test covers that path.

## 2026-12-12 — The streaming cache (T21)

These were set by the assistant while building T21, inside D58 (the
owner's: a size budget, 50 GB by default, least recently used first,
partially watched titles kept, eviction below 10% free) and D9 (a
Postgres cache index with pinning). The first bullet is the proposal
T21 asked for. The owner can change any of them with a word.

- **D62 The cache manager's rules:**
  - **When the floor can't be met any other way, pinned copies go
    too** (T21's proposal). Free space wins over pinning.
    - The floor protects a disk the server, its database and its logs
      may share. A pinned copy only saves a wait: when the viewer
      resumes, the copy is made again (a remux is a stream copy).
    - They go least recently used first, and only while the disk is
      still under 10% free once every unpinned copy not in use is
      gone. They never go for the size alone: when only pinned
      copies are left, the cache stays over its size until those
      titles are finished.
    - Activity records each time (`playback.cache_cleared`). A notice
      (`cache_floor`, a warning) stays up while the floor still can't
      be met: something other than the cache is filling the disk, or
      the copies in use are that big.
    - Other answers the owner could give: never delete a pinned copy
      (the disk may then fill), or delete pinned copies only below a
      lower, hard floor such as 5%.
  - **Pinned means partway through, by the rules the Continue
    watching and Continue listening rows use.** That is a video with
    a position that isn't played, or a book or podcast episode with a
    position that isn't finished and wasn't removed from the row
    (AB11's `hidden`). Any profile's position counts, and so does a
    title past the end of what its row shows.
    - Pinning has no expiry, as D58 and D9 say. A title left partway
      through for months keeps its copy, and a household with many
      such titles can hold the cache over its size for good. If that
      happens, an expiry (pinned for 30 days after the last play, say)
      is the fix to ask for.
  - **In use is a copy being made, or one served in the last 15
    minutes.** No sweep deletes it: not for the size, the floor or a
    missing row. A playing remux is asked for a segment every few
    seconds, so 15 minutes covers a pause. After a longer pause, an
    unpinned copy may go. The player then shows an error, and "Try
    again" makes the copy again.
  - **The index is D9's, built now:** `cache_entries` in Postgres, one
    row per copy, with its size and its last use. T13's segments join
    it. Serving a copy writes its use at most once a minute. Each sweep
    measures the folders first and brings the rows in line, so the
    disk stays the truth: a copy deleted by hand, or a wiped cache
    volume, needs nothing done. A size is the files' length, as the
    web UI counts it.
  - **A copy whose row is gone goes at the next sweep** unless it is in
    use. That covers a deleted file, track or episode, and an episode
    whose download was deleted. A file that is only unavailable (a
    drive unplugged) keeps its copy, under the same size and floor as
    any other.
  - **The size is set in the web UI** (Server → Streaming), in whole
    decimal GB from 1 to 100,000, as the web UI shows sizes. It applies
    at once, since a sweep follows the save. It isn't an environment
    variable, because it can change while the server runs. It isn't in
    the export bundle (IMPORT-EXPORT.md §8).
  - **Room is made before a remux.** Before a video remux starts, a
    sweep makes room for the file's size, counting it against both
    the size and the floor.
    - If the copy can't fit on the disk even then, with 1 GB to spare
      (D16's error threshold), the remux isn't started. The playlist
      answers 507 `cache_full` with a message the player shows.
      Starting the video again (playback-info) tries again. The
      playlist's polls don't, so the player hears why and the cache
      isn't swept on every poll.
    - A copy bigger than the size is still made. The size is a target
      for eviction, not a limit on what can play.
  - **When sweeps run:** 30 s after the server starts, every 10
    minutes, 5 s after a cache job finishes, when an admin saves the
    size, and on "Clean up now".
  - **What isn't managed:** live runs (`live/`, which LTV6 cleans up
    itself), export and import bundles (XFER's own lifecycle) and
    backups (their own folder and retention). None of them is a
    playback copy.

## 2026-12-12 — The audio-only transcode (T22)

These were set by the assistant while building T22. The owner can
change any of them with a word.

- **D63 The sound's conversion and the video's refusal:**
  - **A sound the client can't decode becomes AAC-LC, stereo,
    48 kHz, 192 kb/s,** while the video is copied. T22 said "stereo
    first".
    - Every browser decodes stereo AAC-LC at 48 kHz. 192 kb/s is
      ample for stereo AAC, and small next to the copied video.
    - A 5.1 or 7.1 source is mixed down by FFmpeg's default matrix,
      and a 96 kHz one resampled. A 5.1 AAC rendition, for a client
      that plays it, is STREAMING.md §5 item 9's later option.
  - **The converted copy is a remux of its own,** with its own folder
    (`remux-aac/<file id>`), address (`…/hls-aac/`) and recipe
    (`remux-aac-1`). It doesn't replace the plain copy in its folder.
    - Once devices report what they play (T23, D60), one browser may
      decode a file's sound and another not. Separate folders let
      both copies exist, each with its own stamp.
    - Everything else is the remux's: the three slots (D61), the
      stamp, the failure rule, room made first, and the cache
      manager's `remux` kind (D62). Encoding one stereo AAC track is
      light on any CPU. Stage C's admission control (T11) takes over
      if it ever isn't.
  - **A video the client can't decode is refused** with 422
    `unplayable` and a plain message, such as "This file's video is
    MPEG-2, which the web player can't decode. Parlour can't convert
    video until transcoding arrives." Nothing is started.
    - That's the status and code Live TV gives a channel the client
      can't play (LTV6). The player shows the message.
    - The plan already names what is needed
      (`VideoCodecUnsupported`). Stage B replaces the refusal with a
      transcode.
  - **The web table stays as it is until T23.** AC-3, E-AC-3 and HEVC
    stay in `WEB_CAPS`, although not every browser plays them (S-3).
    T22 puts converting AC-3 and E-AC-3 behind the device reports.
    Taking them out of the table now would convert the sound for the
    browsers that do play it.
  - **A codec the probe didn't name counts as playable,** as before.
    If it doesn't play, the player shows its error (T20). Refusing it
    would block files that may well play.
  - **The playlist addresses don't check the plan.** Playback-info
    decides, and each address makes the copy it names when asked, as
    T20's did. A client that asks for the other copy by its address
    gets it. That only makes a copy of a file the user may already
    watch.
  - **Copies made before T22 are left to the cache.** The web no
    longer asks for a plain copy of a file whose sound it can't
    decode. That copy goes when it is the least recently used (D62).
    While the title is partway through, both of its copies are
    pinned, so the old one stays until the title is finished or the
    floor needs the space.
  - **Video playback-info's `warnings` stays, now always empty.**
    Its one warning, a codec the client can't decode, is gone: the
    sound is converted and the video refused. The field stays so the
    API doesn't change shape.

## 2026-12-12 — Devices report what they play (T23)

These were set by the assistant while building T23. The owner can
change any of them with a word.

- **D64 The device report:**
  - **A report has four parts** (ARCHITECTURE §4, "What a device
    reports"):
    - `direct`: the containers the device plays as files, each with
      the video and sound codecs that play in it;
    - `hls`: the codecs it decodes in Parlour's HLS;
    - `ten_bit`: the video codecs it decodes at 10 bits;
    - `hdr`: the HDR formats it shows as HDR.
    - The codecs are listed per container, not in one list, because
      the answer depends on the container. Headless Chromium plays
      VP8 in WebM but not in MP4, and MP3 sound in an MP4 file but
      not through Media Source Extensions.
    - The names are ffprobe's, as the catalog stores them, and are
      matched without case. A catalog MP4 (`mov`) opens as `mp4`.
  - **HLS sound is tested in MP4.** A remux carries the sound in fMP4
    segments, whatever the file's container (T22's note in TODO.md).
    So the web asks Media Source Extensions about
    `audio/mp4; codecs=…`, the path hls.js takes. In headless
    Chromium an MP4 with MP3 sound plays as it is, while an MKV with
    MP3 sound has its sound converted.
  - **The report goes with playback-info, as a `POST`** of
    `{"caps": …}`. The `GET` stays, for a client that sends nothing.
    - A body, not a query string: a report is a few hundred bytes of
      lists.
    - Another site's `POST` carries no session cookie (SameSite=Lax),
      so it can't plan anything for a signed-in user.
  - **Nothing is kept.** Each play sends its report. A browser's
    answers can change between visits: an update, another screen.
  - **A report that doesn't read is refused,** and nothing is
    started. A bad name, or too many, is a 400 that says what is
    wrong (`capability report: …`). JSON that doesn't parse is a 400,
    and JSON of the wrong shape a 422, as on Parlour's other JSON
    routes (axum's own answers).
    - A name is 1 to 32 letters, digits, `_`, `.` or `-`.
    - A list has at most 64 names, and `direct` at most 16 formats.
    - The body is at most 16 KiB, else 413. Headless Chromium's
      report is 288 bytes.
  - **A report that names no video codec is set aside,** and the
    table used, as if nothing had been sent. No real player decodes
    no video at all, so such a report means the client's test went
    wrong. The table is better than refusing every file.
  - **HDR10 and Dolby Vision need 10-bit decoding.** Their video is
    10-bit, so its codec must also be in `ten_bit`, both to play as a
    file and in HLS. HLG isn't assumed to be 10-bit: some cameras
    record it at 8 bits.
  - **Whether the screen shows HDR doesn't change the plan yet.** A
    device that decodes the video but has no HDR screen plays it
    anyway and shows it as well as it can, until T4 maps HDR to SDR
    on the server. That is better than a refusal. The session records
    `hdr_shown`, and Now Playing says "shown as SDR".
  - **WebM is told from Matroska by the file's extension.** ffprobe
    names both `matroska,webm`, and the catalog keeps the first name.
    So a `.webm` file is planned as `webm`
    (`parlour_playback::container_for_plan`).
    - This also changes the web's table, the fallback: it lists
      `webm`, which no file matched before. A WebM file now plays
      as it is where it used to be remuxed. The apps' table lists
      both names, so nothing changes for them.
  - **The web doesn't claim Matroska.** Chromium answers "maybe" for
    `video/x-matroska`, and only "probably" counts. MKV files stay on
    the remux.
  - **How the web tests.**
    - HLS: Media Source Extensions (`MediaSource`, or
      `ManagedMediaSource` on Safari), as hls.js gets them.
    - Files: MediaCapabilities (`decodingInfo`, type `file`).
    - Where an API is missing: `canPlayType`'s "probably".
    - HDR: only on an HDR screen (`dynamic-range: high`).
    - The test runs once per page load and has 2 s. Past that,
      playback goes ahead without it, and the server uses the
      table. In headless Chromium it took 53 ms.
  - **The tables are otherwise unchanged.** `WEB_CAPS` and
    `NATIVE_CAPS` now plan only for a client that sends no report:
    an app until it reports, or a page whose test failed. Such a
    client is planned as it was before T23, apart from WebM (above).
    - Found while building T23: the apps' table lists `ts` and
      `m2ts`, but ffprobe names both `mpegts`, so neither ever
      matches. An app that sends no report gets a TS file remuxed,
      as before T23. No app plays video yet (Phase 3), and an app's
      report names `mpegts`, so the table is left as it is.
  - **What the catalog can't say yet.** The scan stores no bit depth
    and no Dolby Vision profile.
    - An SDR 10-bit file, common in anime encodes, isn't known to
      need 10-bit decoding.
    - A Dolby Vision profile 5 file, which has no HDR10 base layer,
      counts as any Dolby Vision.
    - T29 adds both to the scan.
  - **Live TV and audio-only media are unchanged.** Live TV's refusal
    and the audio profiles (AB10, CL5) keep their tables.
  - **Playback-info says what its plan came from:** `decided_from`,
    `report` or `table`, in the answer and in the session's plan.
    Now Playing shows it.

## 2026-12-12 — Recovery and playback quality (T24)

These were set by the assistant while building T24. The owner can
change any of them with a word.

- **D65 Recovery and playback quality:**
  - **hls.js is pinned to exactly 1.7.4** (`web/package.json`; the
    web half of R9). T15's values were checked against 1.7.4:
    - EWMA fast 3 / slow 9 and a segment's 6 retries are already its
      defaults, so T15 sets nothing there.
    - Its buffer defaults are 30 s ahead (`maxBufferLength`), 60 MB
      (`maxBufferSize`) and everything behind (`backBufferLength`
      Infinity). T15's profile (90 s, 250 MB, 30 s behind) waits for
      T10's ladder, as T15 says.
    - R9's Media3 half stays with N7.
  - **The VOD config, for now:** `startPosition: 0` (T20),
    `capLevelToPlayerSize` and `capLevelOnFPSDrop` (STREAMING §5 item
    10). With one rung they change nothing yet. They matter once T10
    makes more.
  - **What hls.js does by itself** (seen in the T24 browser smoke):
    - On a stream with one rung, it loads a failed segment again up
      to 6 times, 31 s in all (after 1, 2, 4, 8, 8 and 8 s). That
      holds whatever the failure was: cut off, 5xx, even 4xx. Its rule
      against retrying a 4xx or a cut-off request only decides whether
      to switch rungs, and with one rung there's nothing to switch to.
    - It calls the error fatal, and stops loading, only after that.
    - A failed append (a decode-like fault) is fatal at once.
    - So a blip shorter than about half a minute plays on from the
      buffer, and the ladder isn't needed.
  - **The ladder** (`web/src/lib/recovery.ts`). Each fatal error takes
    the next step:
    1. a network error: `startLoad()` from the playhead;
    2. a media error: `recoverMediaError()`, then the same with
       `swapAudioCodec()`;
    3. any error: reload. The page asks playback-info again, which
       brings a fresh token and starts the remux again if its copy has
       gone, and goes on from the same position, playing if it was;
    4. give up: T20's plain message and Try again.

    The rules around it:
    - **Each step once per spell of trouble.** A spell ends once 10 s
      of media have played since its last step.
    - **A reload at most once a minute,** even across spells. A file
      that breaks at the same place each time ends with the message,
      not in a loop.
    - **A refused request skips `startLoad`.** That is a 4xx other than
      408 and 429: an expired token, or a remux copy that has gone.
      Asking the same address again won't help; a fresh stream may.
    - **An error about the playlist itself goes straight to a reload**
      (`manifestLoadError` and the like). `startLoad` doesn't load the
      playlist again.
    - **Without hls.js** (a direct-play file, or the browser's own
      HLS), only a reload helps. It is tried for a network or decode
      error (`MediaError` 2 or 3) once something has played. Code 4, a
      source the browser can't play, still stops at once.
    - **While hls.js plays, the `<video>`'s own errors are its to
      handle:** it resets the media source itself. Before T24 the page
      stopped playback on such an error while hls.js was still
      recovering.
    - **The viewer sees what is happening** until the video plays
      again: "The connection dropped. Trying again…", "The video hit a
      problem. Trying again…" or "Reloading the stream…".
    - **A pause the viewer makes during a recovery stands.** The page
      plays again only if no pause came meanwhile. hls.js 1.7.4 also
      plays again after a media reset, through its interstitials
      controller.
    - **An administrator's stop stands.** A recovery under way when it
      arrives doesn't start the stream again.
    - **How long it takes:**
      - measured in the smoke: a segment that is never there gave up
        72 s after playback started (hls.js's tries, a reload, its
        tries again);
      - worked out from the same timings, not run: a connection that
        drops every segment load gives up about 95 s after the first
        failure (hls.js's tries, `startLoad`, then a reload, each
        about 31 s). If the server can't be reached at all, the
        reload's own request fails, so it gives up after about 62 s.
  - **What a playback measures** (`web/src/lib/qoe.ts`). The stopped
    report carries it as `qoe`:
    - **Startup:** from the viewer's ask (Start, Resume, the play
      button, a roll) to the first frame.
      - A fresh title's stream is prepared when the page opens, before
        the ask. So a title the viewer starts after that measures
        almost nothing, and the table shows "< 0.1 s".
    - **Stalls:** how many, and how long, after the first frame.
      - A seek's own wait isn't a stall. Nor is the page's own seek to
        a resume point, or after a reload.
      - A seek, a pause or a give-up ends a stall.
    - **Played:** the media time that played, in small steps of the
      playhead. Seeks and jumps don't count.
    - **Rung switches:** changes after the first rung (none until T10).
    - **Dropped and total frames,** as a pair, from
      `getVideoPlaybackQuality()`, read at every timeupdate.
      - The browser starts them again at 0 when the media loads again
        (a reset, a reload). A smaller count is taken as that, so
        nothing is lost.
    - **Average bitrate:** the bits of the segments loaded, over the
      seconds they hold. None for direct play.
    - **Bandwidth:** hls.js's estimate at the end, once at least 2
      segments were measured. None otherwise.
    - **Recoveries:** the steps of the ladder taken.
    - **Error:** what stopped playback, if it gave up. For example,
      `networkError: fragLoadError (HTTP 404)`.
  - **Closing or reloading the tab ends the session too**
    (`pagehide`), so its stopped report and numbers still go out.
    Before T24 they were lost.
  - **How the server keeps it** (`playback_qoe`,
    `crates/server/src/qoe.rs`):
    - one row per playback session, for video only, and only when the
      stopped report names its session;
    - **read field by field.** A bad or missing field costs only
      itself, and the report is never refused for it. The numbers are
      capped, and an error is cut to 120 characters;
    - a second stopped report for the session updates its row, and
      only that profile's;
    - the context (file, client, device, delivery, action, start)
      comes from the session the server holds. After a server restart
      mid-play that is gone, so no row is kept.
  - **Where the next estimate starts** (§5 item 11, S-7). Playback-info
    gives `last_bandwidth_kbps`: the newest bandwidth measured by the
    same device on the same kind of network.
    - **The device is the credential:** a web sign-in, or an app's
      device token. Profiles on one sign-in share it, because the link
      is the device's, whoever watches.
    - **The kind of network is the server's call** (T19): home,
      tailnet or internet. A laptop measured at home doesn't start a
      trip from that.
    - **Without one,** the browser's own guess
      (`navigator.connection.downlink`, Chromium only). Without that,
      hls.js's own rule: the first rung's bitrate, up to 5 Mbit/s.
      Setting any estimate turns that rule off.
    - With one rung, nothing changes on screen until T10 makes a ladder.
  - **The admin sees it** in Server → Sessions, under "Playback
    quality": newest first, 25 at a time.
  - **Kept 90 days.** The Activity clean-up job removes old rows with
    the activity log, and its result says how many (`quality_deleted`).
    The table isn't in the bundle: it measures this host's network and
    players.
  - **Known gaps:**
    - a start that fails before the start report records nothing,
      because there is no session to name;
    - live TV and audio aren't measured;
    - an app's estimate (by device token) is in place, but apps can't
      ask for video playback-info yet (Phase 3);
    - a server restart mid-play loses the row (above).

## 2026-12-13 — The new image (T25)

These were set by the assistant while building T25. The owner can
change any of them with a word.

- **D66 The image and its GPUs** (`Dockerfile`,
  `docker-compose.nvidia.yml`, `docker-compose.intel.yml`,
  `docker-compose.amd.yml`):
  - **Every stage is Debian 13** ("trixie"): `node:22-trixie-slim`,
    `rust:1-trixie` and `debian:trixie-slim`. The server is built on
    the Debian it runs on.
  - **What the runtime installs** (with `--no-install-recommends`, so
    nothing else):
    - `ffmpeg`, which is 7.1 (`7:7.1.6-0+deb13u1` when T25 built it).
    - `intel-media-va-driver-non-free`: Intel's current VA-API driver
      (iHD, Broadwell and newer) in its full build. Debian keeps that
      build in non-free, so the image's apt sources add `non-free` to
      `main`. Debian's own description of the build in main says it
      has "only a limited set of encoders": H.264 from Broxton, HEVC
      and VP9 from Ice Lake.
    - `i965-va-driver`: the older Intel driver, for chips before
      Broadwell.
    - `libvpl2` (the oneVPL dispatcher) and `libmfx-gen1.2` (Intel's
      oneVPL GPU runtime): Quick Sync through FFmpeg's `*_qsv`, on
      Tiger Lake and newer. Older chips' Quick Sync used the Media SDK
      runtime (`libmfx1`). Debian 13 doesn't ship it, and its FFmpeg
      is built with `--enable-libvpl --disable-libmfx`. On those
      chips Intel means VA-API.
    - `mesa-va-drivers`: Mesa's VA-API drivers, `radeonsi` for AMD.
      Debian's FFmpeg already brings Mesa, so it adds almost nothing.
    - `vainfo`, to see what a VA-API device offers.
    - Size: FFmpeg and its libraries take 470 MB installed (with
      `ca-certificates`); the drivers, oneVPL and `vainfo` add 53 MB.
      The image is about 644 MB unpacked, and a pull downloads about
      231 MB. The old image wasn't built alongside, so there is no
      before and after.
  - **What FFmpeg 7.1 offers in the image** (T25's PR has the lists):
    - encoders: NVENC (`h264_nvenc`, `hevc_nvenc`, `av1_nvenc`), QSV
      (H.264, HEVC, AV1, VP9, MPEG-2, MJPEG), VAAPI (H.264, HEVC, AV1,
      VP8, VP9, MPEG-2, MJPEG) and Vulkan (H.264, HEVC). No AMF.
    - hwaccels: `vdpau cuda vaapi qsv drm opencl vulkan`.
    - the filters STREAMING §3 names: `scale_cuda`, `overlay_cuda`,
      `scale_vaapi`, `tonemap_vaapi`, `vpp_qsv`, `tonemap_opencl`,
      `libplacebo`, `zscale` and `tonemap`. No `scale_npp`: NVIDIA's
      NPP isn't free, so Debian's build leaves it out.
    - None of it ran on a GPU here. T1's probe and T26 do that.
  - **NVIDIA: nothing in the image.** On the host, the NVIDIA
    Container Toolkit mounts the driver's libraries into a container
    given a GPU, and FFmpeg loads them when it opens NVENC or NVDEC.
    The image sets `NVIDIA_DRIVER_CAPABILITIES=video,compute,utility`:
    NVENC and NVDEC, CUDA's filters, and `nvidia-smi`. `graphics`
    (Vulkan, for `libplacebo`'s tone mapping on NVIDIA) waits for T4.
  - **No AMF.** Debian's FFmpeg is built without it, and on Linux it
    needs AMD's proprietary driver. AMD means VA-API through Mesa.
  - **A GPU is an override file per vendor, not a Compose profile.**
    A profile turns whole services on or off; it can't add a device
    to the one `parlour` service. So the task's opt-in profiles are
    three files, each adding its GPU to `parlour`. An install names
    one in `.env`, as `COMPOSE_FILE=docker-compose.yml:docker-compose.nvidia.yml`
    (or the `intel` or `amd` file), or passes both files with `-f`.
    Without it nothing changes, and FFmpeg works on the CPU.
    - NVIDIA: a device reservation (`driver: nvidia`, `count: all`,
      `capabilities: [gpu]`).
    - Intel and AMD: `/dev/dri`, passed whole. On a host with two
      GPUs, which render node a backend opens is for T1 and T26.
    - The container runs as root, which may open `/dev/dri`. The
      files show `group_add` with the host's `render` group, for an
      install that runs it as another user.
    - Each file says what the host needs, and how to check:
      `nvidia-smi`, or
      `vainfo --display drm --device /dev/dri/renderD128`.
  - **The flows, made and run with FFmpeg 7.1.** Every flow ran
    inside the image, and 64 of 66 passed. The other two failed on
    how a fixture was made or measured, and pass since:
    - `device_report_flow` marked its HDR10 file with `-color_trc`
      and `-color_primaries` as output options. FFmpeg 7.1 ignores
      those and takes the colour from the frames, so the file wasn't
      HDR10 at all. The fixture now marks the frames (`setparams`),
      which 6.1 and 7.1 both honour. ffprobe 7.1 reads a marked file
      as 6.1 does, so the scan is unchanged.
    - `listening_flow` expected its 30 s MP3 to scan as exactly
      30000 ms. FFmpeg 6.1 and 7.1 both read 30041 ms: whole MP3
      frames, with the encoder's padding. It failed the same way on
      6.1 before T25. The check now allows 100 ms over.
  - **What a merge changes.** CI publishes
    `ghcr.io/nuniesmith/parlour:main` from main. An install that
    pulls it gets Debian 13 and FFmpeg 7.1 at its next pull. One
    that builds from its tree (compose's `build: .`) gets them at its
    next build. No setting, migration or stored data changes. A pull
    request's CI doesn't build the image (only main's does); adding
    that is left for later.

## 2026-12-13 — What can encode here (T1, software)

- **D67 — Each backend must pass a real test encode, run at every
  start and on request. The result is kept in memory and shown on
  Server → Streaming.** This is T1's software part. The hardware part
  comes in Stage C, with T26.
  - **The crate.** `parlour-transcode` was an unused sketch. It now
    has:
    - `ffmpeg.rs`: runs FFmpeg with a time limit and reads what it
      prints;
    - `probe.rs`: the test;
    - one backend, `Software`.

    The `HwBackend` trait is now `kind`, `encoders` and `test_args`.
    T3 adds the arguments for a real plan. T26 adds the hardware
    backends, and each passes the same test.
  - **The test.** FFmpeg (`PARLOUR_FFMPEG`, or `ffmpeg` from the
    `PATH`, as for remuxing) is asked for `-version`, `-encoders` and
    `-hwaccels`. Then each backend runs its test encode: one second of
    a generated 1920×1080 picture at 24 fps and a 440 Hz tone, thrown
    away (`-f null`). The software test encodes the way T3 will:
    - H.264 High, 8-bit 4:2:0, with libx264 `veryfast`;
    - a 2 s GOP with no scene cuts;
    - the stereo 192k AAC that playback already makes.
  - **The results:**
    - **works**: the test encode exited cleanly;
    - **missing**: the build lacks one of the backend's encoders, so
      it isn't tried;
    - **failed**: anything else. The reason is FFmpeg's first three
      lines on stderr. FFmpeg says the cause first and its
      consequences after: given a profile libx264 doesn't have, the
      last three lines would never name the profile.

    If FFmpeg can't be started, every backend fails with that reason.
    An encoder list that can't be read marks nothing missing; the test
    encodes still run and decide.
  - **Time limits.** Each question gets 10 s and each test encode
    30 s; then FFmpeg is killed. A stuck driver can't hang the test.
  - **When it runs.** Once at every start, in the background (serving
    doesn't wait for it), and when an admin presses Test again. One
    test runs at a time. A request that waited for a test gets that
    test's result if it started after the request came in; otherwise
    it runs its own.
  - **Kept in memory, not in the database.** A new FFmpeg arrives with
    a new image, and a new driver with a restart, and both mean a new
    test. That covers ARCHITECTURE §5's "re-probed when FFmpeg/driver
    changes" without a fingerprint to compare. Nothing needs the
    result to outlive the process, and a stored one could only be out
    of date.
  - **What isn't tested yet.** The hardware encoders FFmpeg lists are
    reported, not tested. So is each GPU's driver, which the TODO line
    asks to show: it comes with T26, since only a hardware backend
    has one.
  - **Nothing uses the result yet.** No video is converted until T3,
    which needs the software test passed
    (`TranscodeState::software_works`). A failed test logs a warning
    and shows on the page. The server runs on: direct play, remux and
    the AAC copies don't need libx264.
  - **Admins only.** `GET /api/v1/admin/transcoding` and
    `POST /api/v1/admin/transcoding/probe`. Members get 404, as for
    every admin route (A7). The page asks again every 2 s while a test
    runs, for a minute at most.
  - **What it found.** Both FFmpegs pass, in about 0.3 s on a 4-core
    machine with no GPU: Debian 13's 7.1.6 (the image's) and Ubuntu
    24.04's 6.1.1. 7.1 lists the hardware encoders D66 recorded. The
    time is shown, not judged: T3 and T11 decide how much a CPU can
    carry.

## 2026-12-13 — The ladder table (T10)

- **D68 — The ladder is a table in `core`. Each file gets the rungs
  that suit it: none bigger than the source, none needing more bits
  than it has, and each a real step up.** This is T10. Nothing plays
  the ladder until T3.
  - **The table** (`parlour_core::ladder::H264_V1`), in kb/s:

    | Rung | Box | Least | Cap |
    |---|---|---|---|
    | 360p | 640×360 | 400 | 800 |
    | 480p | 854×480 | 1200 | 1500 |
    | 540p | 960×540 | 2000 | 2000 |
    | 720p | 1280×720 | 3000 | 4500 |
    | 1080p | 1920×1080 | 6000 | 8000 |

    Every rung is H.264 High. One sound track goes with all of them:
    AAC-LC stereo, 48 kHz, 128 kb/s. A player starts at 540p unless
    it has something better to go by, such as T24's seed: the
    bandwidth last measured on that device.
  - **What a range means.** TODO gave each rung a range (720p 3–4.5
    M). The research behind the numbers isn't in the repo, so T10
    reads them this way:
    - the top is the rung's cap, the encoder's maximum rate. T3
      encodes with capped quality (STREAMING.md §5 item 8), so easy
      pictures use less;
    - the bottom is the least at which that size looks right in
      H.264. A file with less than that can't fill the rung.

    Each rung's least is above the cap of the one below. So every rung
    is a step up in bits as well as in size.
  - **Which rungs a file gets** (`Ladder::plan`). Going up the table,
    the picture is fitted inside each box, keeping its shape. A
    portrait picture turns the box. Sides are even: a scaled side is
    rounded to the nearest even number, as FFmpeg's `scale=W:-2`
    does. The sizes of 57 scaled rungs, from 16 files of different
    shapes, match FFmpeg 6.1's own. The plan stops at three limits:
    - **Never scaled up.** The first box that holds the picture at its
      own size gives the last rung. That rung is the source's size,
      named for the box: a 1440×1080 file's top rung is 1440×1080,
      "1080p".
    - **A real step.** A rung needs at least 1.2 times the pixels of
      the one below. A 1288×724 file stops at 720p (1280×720): its own
      size would look the same, at up to 8 Mb/s instead of 4.5. The
      table's smallest step, 480p to 540p, is 1.26 times.
    - **The file's bit rate.** A rung whose least is above it isn't
      made: a 1080p file at 5 Mb/s tops out at 720p. Each rung's cap
      is lowered to the file's rate when that is lower, since an
      encode can't add detail the file doesn't have. The first rung
      is always made, capped at the file's rate if need be.
  - **Which bit rate.** The video stream's own when the scan has it,
    otherwise the whole file's. The scan reads FFprobe's stream
    `bit_rate`, which Matroska files don't give (checked: `N/A` for
    an MKV, a figure for the same streams in an MP4). The whole
    file's rate counts the sound too, so it errs high. With no rate
    at all, only the size limits the plan.
  - **The start** is the 540p rung, or the biggest one below it when a
    file doesn't get 540p.
  - **No 2160p rung.** A 4K file's top rung is 1080p. 4K plays
    directly, or later from a pre-transcode (T14).
  - **The ladder's sound is 128 kb/s; D63's copies stay at 192.** The
    ladder's track goes with every rung, including the 360p one at
    400–800 kb/s, where 192 kb/s would be up to a third of the
    stream. D63's copies go with the original video, where 192 is
    small.
  - **Left for T3.** The scan records only the stored size, not the
    frame rate or a phone's rotation flag:
    - the H.264 level and the playlists' `CODECS`, which depend on
      the frame rate;
    - whether the low rungs halve a 50 or 60 fps source;
    - a rotated phone video. It gets the same rungs as an unrotated
      one, with width and height swapped, since the fit goes by the
      long and short sides.

    A DVD's 720×480 is sized as stored. FFmpeg carries its pixel shape
    over, so a 540×360 rung still shows at 16:9 or 4:3 (checked).
  - **Who uses it.** T3 encodes a plan, T11 counts its rungs against
    the encoder's budget, and T6's uplink share drops the rungs above
    a session's share. T17's HEVC ladder would be a second table, held
    to the same rules by `Ladder::check`.

## 2026-12-13 — A fix from the review (REVIEW-2026-12-13)

Set by the assistant in the review's PR. The owner can change it with
a word.

- **D69 — While a remux starts, a lost look at its playlist is tried
  again.** This is R3.
  - **The rule.** The player asks for the playlist every 2 s while it
    waits. A look that gets no answer, or a 502 or 504 from the proxy
    in front of the server, is treated like a 503: the player keeps
    waiting.
  - **What still ends the wait:**
    - a minute with no progress (`STUCK_MS`). The message then says
      the server couldn't be reached, if the last look didn't reach
      it;
    - any other answer, with the server's message, as before.
  - **Why.** A restart behind the proxy, or a phone changing
    networks, ended playback before it began. The viewer saw only the
    browser's own text: "Failed to fetch", "Load failed" or
    "NetworkError when attempting to fetch resource.".
  - **Where.** `pollOutcome` and `stuckMessage` in
    `web/src/lib/remux.ts`, with their tests. Once playback runs,
    T24's recovery ladder (D65) handles errors, as before.

## 2026-12-14 — What the scan records about video (T29)

Set by the assistant while building T29. The owner can change any of
them with a word.

- **D70 — The scan records each video's depth and Dolby Vision
  record, probes the catalog once more for them, and gives every probe
  a time limit. The plan reads them.**
  - **What is recorded** (ARCHITECTURE §7, the migration's comments):
    each video stream's bit depth, Dolby Vision profile and base-layer
    compatibility id, frame rate and rotation, in `media_streams`.
    Each column is nullable, with a range CHECK.
    - A value the probe can't read is null; it never fails the probe.
      ffprobe's output differs between versions and codecs: 6.1 gives
      `bits_per_raw_sample` as text, and none at all for HEVC, whose
      depth then comes from the pixel format.
    - Rotation is the display matrix's: degrees counter-clockwise, in
      (-180, 180], and 0 when the file has none. FFmpeg 4's `rotate`
      tag counts clockwise, so it is negated.
    - The frame rate and rotation are for T3. Nothing reads them yet.
  - **The re-probe** (T29's proposal, taken).
    `media_files.probe_version` holds the probe's version
    (`parlour_catalog::PROBE_VERSION`, 1 now). Rows from before T29
    are 0. A scan probes an unchanged video file again when its
    version is older, once. A later change to what the probe reads
    raises the number.
    - Only what the probe gives is replaced: the container, the
      duration and the streams. The bytes are the same, so the file
      keeps its subtitle tracks and their ids, which the subtitle
      cache files its copies under (T21), and its segment detection
      and fingerprint (SEG2, SEG3).
    - **A re-probe that fails leaves a file that read well as it
      was.** It is tried again at the next scan. A mount that stops
      answering mustn't cost the catalog its streams. A file whose
      probe had failed before takes the new error and version, so it
      isn't probed at every scan: an unchanged file whose probe failed
      never was.
    - The scan counts them apart, as `reprobed_files`. The
      `scan.completed` activity entry carries the count.
    - The audiobook scanner doesn't use the version. It rebuilds a
      book's rows when a file changes, and its streams are sound,
      with nothing new to record.
  - **A time limit of 60 s** (R8; T29's proposal, taken). Each
    ffprobe, and each audiobook cover extraction, runs as T1's runner
    runs FFmpeg: `tokio::process`, stdin closed, `kill_on_drop`, and
    `parlour_catalog::PROBE_LIMIT`. One that runs past it is stopped,
    and is a probe error. The podcast paths use the same, in place of
    `spawn_blocking`.
    - Why a minute: a probe of a local file takes well under a
      second, and a slow network mount gets time to answer. One that
      never answers now costs a minute per file, where it held the
      scan job until a restart.
    - `PARLOUR_FFPROBE` and `PARLOUR_FFMPEG` name the tools for all
      of them; the audiobook probe and the cover extraction used to
      run whatever `ffprobe` and `ffmpeg` were on `PATH`.
  - **10-bit decoding by the depth.** Video of more than 8 bits needs
    its codec in the report's `ten_bit`, to play as a file and in
    HLS. 12-bit asks the same: a report can't say more. For a file the
    catalog has no depth for, D64's rule stands: HDR10 and Dolby
    Vision are 10-bit.
    - What changes for viewers: SDR 10-bit H.264, common in anime
      encodes, is refused to a browser that decodes H.264 only at 8
      bits, with a plain message. Before, it was sent to a browser
      whose own report said it couldn't decode it. 10-bit HLG now
      needs 10-bit decoding too; 8-bit HLG doesn't.
  - **Dolby Vision profile 5 needs a client that shows Dolby Vision**
    (T29's proposal for a client that sends no report, taken).
    - The rule: a Dolby Vision record whose base-layer compatibility
      id is 0, as profile 5's is, needs `dolby_vision` in the
      report's `hdr`. Otherwise the plan is `HdrToneMap`, refused
      until T4 maps HDR to SDR, and the message says why.
    - **A client that sends no report is refused it too.** The tables
      don't say whether a screen shows Dolby Vision. Profile 5's base
      layer isn't in a colour space other screens read, so a screen
      that can't process Dolby Vision shows it in the wrong colours.
      D64 lets other HDR through to screens that may not show it,
      because that picture is only flatter; this one would be wrong.
    - Profiles 7 and 8 plan as their base layer: HDR10 (7 and 8.1),
      SDR (8.2) or HLG (8.4). A record whose compatibility id the
      probe couldn't read is planned as before T29.
  - **The web tests Dolby Vision as profile 5**: `dvh1.05.06`, where
    T23 tested profile 8 (`dvh1.08.06`). The claim now decides a plan,
    and only profile 5 needs Dolby Vision's own processing. A browser
    that takes profile 8 alone no longer claims Dolby Vision. It shows
    such a file's base layer, and Now Playing says so (next).
  - **Now Playing names the base layer that is shown** (the session's
    `hdr_shown_as`). Dolby Vision that a client doesn't show plays as
    its base layer, so a profile 8.1 file on an HDR10 screen reads
    "DOLBY VISION (shown as HDR10)". T23 said "shown as SDR" for any
    HDR a report didn't list; it still does where the screen doesn't
    show the base layer either, and where the base layer isn't known.
  - **How it was checked.** The probe's fixtures are real ffprobe 6.1
    output for clips made on the build host
    (`crates/catalog/tests/fixtures/ffprobe/README.md`). No free
    encoder makes Dolby Vision, so the Dolby Vision clips are HEVC
    with a configuration record written into the MP4: ffprobe reads
    the record as it would from a real file, but their pictures
    aren't Dolby Vision. `video_facts_flow` scans with a stand-in
    ffprobe that prints them.
    - Debian 13's ffprobe 7.1.6, the image's (D66), read the same
      clips. It gave the same value in every field the probe reads.

## 2026-12-14 — A stalled FFmpeg is stopped (T30)

Set by the assistant while building T30. The owner can change it with
a word.

- **D71 — A cache job's FFmpeg with no progress for 2 minutes is
  stopped, and the job fails.** This is REVIEW-2026-12-13 R1.
  - **The rule.** Every cache job (the remux, the AAC remux, the
    audio copy) runs FFmpeg with `-progress pipe:1 -nostats`. The
    server reads its blocks. When neither `out_time_us` nor
    `total_size` has moved past its highest value for 120 s
    (`REMUX_STALL`), FFmpeg is killed. The clock starts when FFmpeg
    starts, so one whose input never opens is stopped too.
    - For HLS output FFmpeg gives `total_size=N/A`, so a remux moves
      by its time alone. A time that goes back isn't movement.
    - The last block (`progress=end`) counts as movement: FFmpeg is
      finishing.
  - **What follows.** The job fails as `no progress for 120 s`, and
    its slot goes to the next job waiting. The failure sticks for its
    stamp, as any failure does (T20): "try again" gets the same
    answer until the file changes or the server restarts.
  - **Why 2 minutes** (T30's proposal, taken). FFmpeg reports twice a
    second, and a stream copy reads far faster than real time. A slow
    network mount that answers late still moves within two minutes.
    One that stopped answering now holds a slot for two minutes,
    where it held it until a restart. The player gives up after a
    minute (`STUCK_MS`) anyway, so a shorter limit would only free
    the slot sooner; it would also fail more copies on a busy disk.
  - **The reason travels.** Every failure, a stall or an exit, ends
    with the last three non-empty lines of FFmpeg's stderr, in the
    log and in `.failed`: `ffmpeg exited exit status: 1: <lines>`.
    The cause is usually FFmpeg's last word, unlike the probe's test
    encode (T1), whose first words are kept.
  - **Not this rule:** a copy nobody watches any more (T12 reaps
    those), and a transcode that runs too slowly (T27, which reads
    the same progress).

## 2026-12-14 — The plan names the transcode (T2)

Set by the assistant while building T2. The owner can change any of
them with a word.

- **D72 — A video transcode is planned as a ladder an encoder runs,
  or refused with what stops it; the profile's language picks the
  sound.**
  - **HDR waits for tone mapping** (T2's proposal, taken). The ladder
    is 8-bit H.264 SDR, so converting HDR means mapping it to SDR,
    which is T4. Until then an HDR video that needs converting is
    refused in plain words, with any encoder. Converting it without
    the mapping would play with washed-out colours.
  - **The CPU gets two rungs** (S-6 point 4) until T11 measures what
    it runs: the ladder's start rung (540p) and the file's best rung.
    So a player starts where it would on the whole ladder, and a fast
    network gets the best picture. A file with two rungs or fewer
    keeps them all.
  - **A refusal names what stops the conversion:** HDR, no encoder
    whose test encode passed (T1), no picture size, or, when the CPU
    could run it, that the server serves no video transcode until T3.
  - **The sound (review M1)** is the first audio stream in the
    profile's language, else the one the file marks default, else the
    first. Languages match literally until review M2 normalises them.
    - The remux maps that stream. Its stamp gains `:a<place>` and its
      address `&audio=<place>` when it isn't the first, so every copy
      made before T2 is kept.
    - One folder holds a file's remux whichever stream it carries. A
      viewer who wants another stream waits for the copy running,
      then it is made again for them, as for a file changed in place.
  - **Picture subtitles** (PGS, VobSub, DVB) that won't be shown are
    named in playback-info's `warnings`: in the web player always, in
    an app only when it plays a remux. T5 burns them in.
  - **Not in the plan yet:** the network kind and the uplink share
    (T6), and the GPU budget (T11).

## 2026-12-14 — Languages match across naming systems (review M2)

Set by the assistant while fixing review M2. The owner can change it
with a word.

- **D73 — Every name of a language reduces to one key when matching;
  nothing stored is rewritten.**
  - **The key** (`parlour_core::language::key`) is the ISO 639-1 code
    where the language has one, else its ISO 639-2 code. It reads
    ISO 639-1, both forms of 639-2 (MP4's `deu`, Matroska's `ger`),
    BCP 47 tags by their primary language, and English names, from a
    table of about 75 languages. A 2- or 3-letter code outside the
    table is its own key. `und`, `mul`, `zxx` and `mis` match nothing.
  - **The region and script don't count:** a profile's `pt` finds
    `pt-BR` and `pt-PT` alike, and `zh` finds both scripts.
  - **Matched, not stored.** The review proposed normalising at scan
    and on profile save. Matching by key instead needs no migration,
    rescan or re-probe, and the player keeps showing each track's own
    tag (`pt-BR`, not `pt`). A sidecar's language is stored as its
    file name gives it, in BCP 47's case; an English name is stored as
    its ISO 639-1 code.
  - **`hi`** right after a language (`Movie.en.hi.srt`) is Bazarr's
    hearing-impaired mark, so the track is SDH. Alone (`Movie.hi.srt`)
    it is Hindi.
  - **Not covered:** native names (`Deutsch`, `Español`) and region
    names (`Brazilian`). Bazarr and the *arr apps write codes.

## 2026-12-14 — Software video sessions (T3, Stage B)

- **D74 — Decode once per viewer, at most two CPU jobs.** A web
  sign-in identifies the device, so two devices on one profile can
  watch the same file independently. The limit is provisional until
  measured on oryx. A third waits for a slot. A stopped report, a new
  plan for that device and file, or 120 s without a request ends the
  session. T13 owns reuse and T12 the encode-ahead window.
- **Picture.** Apply the scan's quarter turn before sizing. Below a
  720-pixel short side, halve rates over 40 fps to save CPU. Keep
  the source rate otherwise. Choose the first H.264 High level fitting
  the coded picture (16×16 blocks rounded up), rate (assume 30 if
  unknown) and cap. The playlist uses `avc1.6400` plus the level in
  hex. D72's HDR refusal stands until T4.

  | Level | Blocks/frame | Blocks/s | High kb/s |
  | --- | ---: | ---: | ---: |
  | 3.0 | 1620 | 40500 | 12500 |
  | 3.1 | 3600 | 108000 | 17500 |
  | 3.2 | 5120 | 216000 | 25000 |
  | 4.0 | 8192 | 245760 | 25000 |
  | 4.1 | 8192 | 245760 | 62500 |
  | 4.2 | 8704 | 522240 | 62500 |
  | 5.0 | 22080 | 589824 | 168750 |
  | 5.1 | 36864 | 983040 | 300000 |
  | 5.2 | 36864 | 2073600 | 300000 |

- **One timeline across seeks.** Allow negative decode timestamps for
  B-frames and AAC priming, so the picture starts at zero. FFmpeg puts an output offset in
  the init's edit list. Changing it on a seek fails when the player
  keeps the old init. Instead the server adds the run's start time to
  each served fragment's `tfdt` and `sidx`, in that track's ticks.
  FFmpeg's single-track HLS output numbers fragments from one in
  `mfhd`, so segment 7 with sequence 1 started at 42 s, and segment
  7 with sequence 8 started at zero. Both play at 42 s relative to
  the start of the film.
- **One end for picture and sound (2026-12-27, R25-15).** A file's
  picture and sound rarely end together, and both are listed for as
  long as the file says it is. Whichever ends first holds its last
  picture, or is silent, until then, also in a run that starts after
  its end. A rest under a quarter of a second after the last six-second
  mark isn't listed, because it may hold no picture at all.

## 2026-12-14 — The segment cache (T13)

- **D75 — A converted ladder is kept, shared and resumed.**
  - **Layout and key.** `hls/<file id>/<ladder key>/`, a folder per
    rendition with `init.mp4` and `seg-NNNNN.m4s`. The key is 16 hex
    digits of a SHA-256 over the source's size and modification time,
    the recipe's version (`RECIPE_VERSION`, bumped whenever the
    arguments change what is encoded), the backend, the renditions, the
    sound track and the length. The rung a player starts on isn't in
    it. A copy made another way is never mixed in.
  - **One timeline on disk.** A fragment from a run that started part
    way is aligned (D74) the first time it is served and written back,
    with its `mfhd` sequence set to what a run from the start gives.
    It then reads as aligned and streams from disk with `Range`. Each
    run writes its init segments under its own name; the first whole
    one is linked as the rendition's `init.mp4`, never overwritten.
  - **Sharing.** Sessions keep their own addresses over a shared
    ladder. A request for a segment up to two past a run's next joins
    that run; any other missing segment starts a run at the first
    segment missing from there. A run stops when no session is attached
    to it, or when it reaches a later run's start. The two-run limit
    (D74) counts FFmpegs, not viewers.
  - **Claims (R5).** Every job writing into the cache claims its
    folder or file first: remuxes, audio copies, subtitle extractions,
    and each session its ladder. A sweep checks the claims and moves a
    copy aside under one lock, then deletes it, so nothing claims a
    copy between the check and the delete.
  - **Expiry.** A ladder without its `.complete` marker goes after 7
    days unused, unless its title is pinned. A finished one follows
    the cache's size and floor like any copy.
  - **HTTP (R7).** Ladder segments and init segments carry
    `Cache-Control: private, max-age=31536000, immutable`: a session's
    address names fixed content and carries a token. Remux segments
    stream with `Range` too, but aren't marked immutable: a remux made
    again reuses their names.

## 2026-12-14 — The ahead window (T12)

- **D76 — Convert two minutes ahead, and give way when abandoned.**
  - **The window** (`transcode::window`, a pure function). A run stops
    once the segment it writes next is more than 20 past the furthest
    one its viewers last asked for. A viewer whose segment has fewer
    than 10 made from it (itself included) starts a run at the first
    missing one, a minute before the player needs it. The server's
    window is separate from the player's buffer.
  - **Stopped means killed.** A paused FFmpeg keeps its memory and, on
    a card, its encoder sessions (S-6). The cached segments (D75) make
    a restart cheap: it starts where the ladder ends.
  - **Abandoned remuxes.** A video remux nobody has asked about (its
    playlist or a segment) for 10 minutes is stopped when another
    remux waits for a slot, and its folder deleted: an event playlist
    can't be resumed. Asked again, it starts afresh. Only as many give
    way as are waiting. Audio copies have no slots and never give way.
  - Reaping idle transcode sessions stays D74's 120 s.

## 2026-12-15 — NVENC (T26, Stage C)

- **D77 — The card first, the CPU as the fallback.**
  - **Preference.** `backends()` lists NVENC, then software. A video
    transcode uses the first whose test encode passed; NVENC gets two
    rungs, as software does, until T11 measures the card and Stage D
    runs the full ladder.
  - **Encoder.** `h264_nvenc`, preset `p4`, tune `hq`, High, `-rc vbr
    -cq 23 -b:v 0` under each rung's `-maxrate`/`-bufsize` and level:
    the software ladder's capped quality, 2 s forced IDR keyframes and
    segments. Scaled with `scale_cuda` to 8-bit NV12.
  - **Decoder** (`card_decodes`, a pure function of the scan's facts).
    NVDEC for 8-bit H.264, MPEG-2 and VC-1, and 8- or 10-bit HEVC and
    VP9. Otherwise, and for an unknown depth, a rotated picture (turned
    upright on the CPU) or AV1 (only RTX 30 and later), the CPU decodes
    and `hwupload_cuda` moves each frame to the card once.
  - **The test** uploads the generated picture, scales it on the card
    and encodes it as runs do (R9). It doesn't exercise NVDEC.
  - **The card's name and driver** come from `nvidia-smi`, within T1's
    time limit, and show beside the result on Server → Streaming.
  - **Unchecked on a card.** CI and the orb have no GPU: FFmpeg 7.1
    parsed every option and stopped at loading CUDA. The owner's
    GeForce run is owed before this is called done.

## 2026-12-15 — Failover between backends (T27, first half)

- **D78 — A run that fails before its first segment moves its viewers
  to the next backend.**
  - **When.** A run ends in an error (FFmpeg failed to start, exited
    with an error, or stalled) before it wrote a segment. Errors after
    a segment are told to the player as before (500): its stream has
    one backend's segments, and another's init doesn't fit them.
  - **Who moves.** The run's sessions that haven't been served an init
    segment or segment. A session already served stays and fails.
  - **Where.** The next backend after the failed one in `backends()`
    whose test passed: its own ladder (the key names the backend,
    D75), at the run's segment, under the same session address, so the
    player's polls carry on. The rungs stay as planned; today every
    backend has two.
  - **Why is kept** on the session: `nvenc failed before its first
    segment:` and FFmpeg's last line, cut to 240 characters. Now
    Playing shows the encoder and, in red, the reason.
  - **Strikes.** A backend that fails three sessions in a row, each
    moved on, counts as failed until the next test (start or Server →
    Streaming). A run of it that makes a segment clears its count.
    Kept in memory, beside the test's result. A failure on a live
    channel (D151) counts only when the CPU then makes that channel
    (2026-12-28, R25-51). Three tries at one that no encoder could make
    used to stop films from being converted.
  - **Not yet.** The speed watchdog (§5 item 2) waits for T11's
    budget. VAAPI and QSV join the chain when they are built.

## 2026-12-16 — VA-API for Intel and AMD (T26, Stage C)

- **D79 — VA-API between the NVIDIA card and the CPU.**
  - **Preference.** `backends()` lists NVENC, VA-API, then software.
    QSV, when built, goes before VA-API (ARCHITECTURE §5). VA-API gets
    two rungs, as the others do, until T11 measures the GPU. T27's
    failover takes a session that fails on NVENC to VA-API when its
    test passed, and on to the CPU from there.
  - **Device.** `PARLOUR_VAAPI_DEVICE`, default `/dev/dri/renderD128`
    (the first GPU's render node). It is opened once per FFmpeg as
    `-init_hw_device vaapi=va:<node>`; the upload, the scaler and the
    decoder all use it.
  - **Encoder.** `h264_vaapi`, High, `-rc_mode VBR`, aiming at three
    quarters of each rung's cap (`-b:v`) under its `-maxrate` and
    `-bufsize`. Explicit, because the driver's automatic choice differs
    between Intel and AMD; constant quality (`ICQ`/`QVBR`) isn't
    offered by every driver. 2 s forced keyframes, scene cuts off;
    VA-API has no `-forced-idr`, and every keyframe it is asked for is
    an IDR. Levels as `h264_vaapi` names them (`4`, not `4.0`).
    Scaled with `scale_vaapi` to 8-bit NV12.
  - **Decoder** (`vaapi_decodes`, a pure function of the scan's facts).
    The GPU decodes 8-bit H.264 and MPEG-2, and 8- or 10-bit HEVC and
    VP9: what every Intel GPU from Kaby Lake and every AMD GPU Mesa
    drives can. Not VC-1 (newer Intel dropped it) nor AV1 (older GPUs
    lack it); an unknown depth or a rotated picture, as for NVENC.
    Otherwise the CPU decodes and `hwupload` moves each frame once,
    before the split. A source the GPU can't decode after all fails
    before its first segment, and T27 moves the session to the CPU.
  - **The test** uploads the generated picture, scales it on the GPU
    and encodes it as runs do (R9). It doesn't exercise the decoder.
  - **The driver** comes from `vainfo --display drm --device <node>`'s
    `Driver version:` line, with the node, within T1's time limit.
  - **Unchecked on a GPU.** The orb and CI have none: FFmpeg 7.1
    stopped at opening the device. A run on an Intel or AMD host is
    owed before this is called done.

## 2026-12-16 — Quick Sync for Intel (T26, Stage C)

- **D80 — Quick Sync before VA-API, on the same GPU.**
  - **Preference.** `backends()` lists NVENC, Quick Sync, VA-API, then
    software (ARCHITECTURE §5). QSV gets two rungs until T11 measures
    the GPU. On an Intel GPU older than Tiger Lake, which Debian 13's
    oneVPL can't drive, QSV fails its test and VA-API is used; on AMD
    it fails and VA-API is used. T27's failover goes the same way.
  - **Device.** The same render node as VA-API (`PARLOUR_VAAPI_DEVICE`,
    default `/dev/dri/renderD128`): oneVPL runs over VA-API on Linux,
    so FFmpeg opens `vaapi=va:<node>` and derives `qsv=qs@va` from it.
  - **Encoder.** `h264_qsv`, preset `medium`, High, look-ahead off (it
    delays every segment). Variable bitrate at three quarters of each
    rung's cap under its `-maxrate`/`-bufsize`, as VA-API (D79).
    2 s forced keyframes with `-forced_idr 1` (QSV's spelling), scene
    cuts off. Levels as level_idc (`40`): `h264_qsv` has no level
    names. Scaled with `scale_qsv` to 8-bit NV12.
  - **Decoder.** VA-API's (`vaapi_decodes`, D79), its frames mapped to
    QSV with `hwmap` rather than copied. Otherwise the CPU decodes and
    `hwupload` moves each frame once, before the split.
  - **The test** uploads, scales and encodes as runs do (R9), and
    `vainfo`'s driver line shows beside it, as for VA-API.
  - **Unchecked on a GPU.** FFmpeg 7.1 stopped at opening the device.
    A run on an Intel host (Tiger Lake or newer) is owed.

## 2026-12-16 — The converting budget (T11, Stage C)

- **D81 — Admit a session only within its backend's budget.**
  - **NVENC:** encoder sessions, one per rung of each running run. 12
    per system (the GeForce driver's limit today), overridden with
    `PARLOUR_NVENC_SESSIONS` because drivers change it. Headroom: one
    session.
  - **QSV, VA-API and software:** throughput. After a backend's 1 s
    test passes, a 5 s timed encode of the same picture gives the
    pixels a second it converts, kept with T1's result and shown on
    Server → Streaming as times real time at 1080p. A rung costs its
    width × height × frame rate (30 when unknown). Headroom: 20% of
    the measurement. Not measured (the timed encode failed): no limit
    but T3's slots.
  - **Admission** (`budget::admit`, a pure function): the running
    runs of that backend, less any the starting device's own session
    of the same file uses (it is replaced), plus the new ladder's
    rungs smallest first. Whole if it fits; otherwise as many of the
    smallest rungs as fit, and the video sentence says so; otherwise
    503 `unavailable` with a plain message. A ladder another viewer's
    run is already making costs nothing.
  - **Remux or direct play instead** (TODO's step 2) isn't taken: a
    session reaches admission only when the client can't play the
    file as it is or repackaged.
  - **T3's two slots** stay for the CPU only, as a backstop until T3's
    timing check on the owner's host; hardware runs take none.
  - **Unchecked:** the NVENC limit on a card, and the measurement on
    the owner's CPU and GPUs.
- **D82 — Share one upload budget across remote videos (T6).**
  Server → Streaming accepts a total in kb/s, off until set. Show the
  highest off-LAN player measurement as a hint, never as a speed test.
  Public and unreadable forwarded hops always count. Tailnet counts
  unless the admin exempts the whole tailnet, including devices away.
  Count video conversions from planning and copies from their start
  report. Divide equally at planning and on every master request.
  Convert copies above their share. Start at the highest listed peak
  that fits, including sound. Return 503 if none fits rather than
  advertise a rate the connection cannot sustain. Existing file
  transfers and cached playlists do not change until the player asks
  again. Bundle v4 drops the profile cap; read and ignore older caps.
- **D83 — Watch both speed and complete segments (T27).** Below
  1.1× for 20 seconds of measured samples, drop the highest rendition
  at the next complete boundary. Missing speed or a sample at 1.1×
  or above resets the clock. Keep a single remaining rendition and
  tell Now Playing when it falls behind. Each replacement keeps the
  session URL and uses the smaller ladder's cache key. The web player
  reloads that master on HTTP 410 rather than requesting the original
  plan again. Independently, 12 seconds without a complete set of
  fragments triggers one retry at the first missing segment. A second
  stall there follows normal failure handling to bound retries.
- **D84 — Now Playing shows a conversion as it runs (T8).** Each
  video conversion lists its sizes, FFmpeg's latest `speed` (below
  1× it is marked slower than playback) and its command line. The
  command is the run's own words, each quoted for a POSIX shell where
  needed, after `cd` into the ladder's folder, since FFmpeg writes
  relative names there; it carries file paths but no tokens. Between
  runs (far enough ahead, or waiting for a CPU slot) speed and command
  are null and the page says it isn't converting right now. R6: the
  Playback quality pager's cursor is (`ended_at`, `session_id`), in
  the list's order, so rows ending at the same moment are never
  skipped. A `before` without `before_session` still works and skips
  ties, as before.
- **D85 — The web player's buffer profile (T15).** hls.js holds
  90 s ahead (`maxBufferLength`), growing to 120 s at most
  (`maxMaxBufferLength`), up to 250 MB (`maxBufferSize`), and 30 s
  behind (`backBufferLength`). 1.7.4's own are 30 s, 600 s, 60 MB and
  everything behind. 90 s at the top rung (1080p, 8 Mbit/s plus
  sound, about 91 MB) is over the default's 60 MB, which would cut the
  buffer short silently. 30 s behind keeps a short jump back instant
  and frees the rest, which T16's TV browsers will need. The ABR rules
  (EWMA 3/9, retries) stay 1.7.4's defaults, as T24 found them.
- **D86 — What a public listener sends and refuses (T9).**
  - **Headers on every answer:** `Content-Security-Policy:
    default-src 'self'; script-src 'self' 'unsafe-inline';
    style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:
    https:; media-src 'self' blob: https: http:; worker-src 'self'
    blob:; connect-src 'self'; font-src 'self' data:; object-src
    'none'; base-uri 'self'; form-action 'self'; frame-ancestors
    'none'`, plus `X-Content-Type-Options: nosniff` and
    `Referrer-Policy: same-origin`. The built `index.html` also
    carries SvelteKit's meta policy, which pins its one inline
    script by hash. A browser enforces both, so only that script
    runs inline. Remote images cover TMDB posters and directory
    artwork in admin pages. Remote media covers an episode that
    isn't downloaded, which redirects to its enclosure. hls.js needs
    `blob:` media and a `blob:` worker. A header a route sets itself
    (the enclosure redirect's `no-referrer`) is kept.
  - **HSTS** (`max-age=31536000`, no `includeSubDomains`) goes only to
    a client on the public route, judged by T19's network kind. LAN
    and tailnet use over plain HTTP is unchanged.
  - **PINs** use A1's limiter, keyed on the profile and on the
    client's address: four free tries, then a lock of a minute that
    doubles. A request with no PIN isn't counted.
  - **Stream tokens (review L12)** still live 6 h. Each request
    re-checks the profile's account (it exists and isn't disabled)
    and the profile's access: the library grant and rating, D41, or
    the channel's grant. So a token never outlives the access it was
    minted for. This costs one or two small queries per playlist or
    segment request, and players need no refresh. A shorter life
    with refresh can follow if 6 h itself proves a problem.
  - **Invites (review L15):** claiming the invite (`FOR UPDATE`)
    and creating the account happen in one transaction. A taken name
    rolls back and leaves the invite unused.
  - **Server-side fetches (review L3):** publisher-chosen URLs (feed
    checks, episode downloads, chapters and artwork) go through a
    connector that refuses any connection whose remote address isn't
    public: loopback, RFC 1918, 100.64/10 (CGNAT and the tailnet),
    link-local, unique-local, multicast, documentation and reserved
    ranges, and IPv4 inside IPv6. It checks the address actually
    connected, so it covers redirects and DNS rebinding. Live TV
    sources and guides stay unguarded, because an admin points them
    at a tuner on the LAN on purpose. D181 adds titles' pictures and
    the radio directory's stations to what is guarded.
- **D87 — Drawing picture subtitles into the video (T5).** The viewer
  chooses an embedded PGS, VobSub or DVB track (`?subtitle=<id>` on
  playback-info). The server draws it in when the client can't show
  it itself: always for the web player, and for an app whenever it
  doesn't play the file itself, because a remux carries no subtitles.
  - **The plan.** It becomes Transcode, `SubtitleBurnIn`, unless the
    video is converted anyway, in which case it keeps that reason. The
    burn beats the upload share's reason; the share still limits the
    ladder. An HDR video or a missing encoder still blocks the
    conversion, so the video plays as it would without the burn, and
    a warning says so.
  - **The filter.** `[0:N]scale=W:H[sub];[0:v:0][sub]overlay=eof_action=pass`
    runs on the CPU before the split. The canvas is scaled to the
    video's upright size, because a cropped film's subtitles are often
    drawn for the uncropped frame. On a card the CPU decodes, even a
    source NVDEC or VA-API could decode, and uploads after the
    overlay. `overlay_cuda`, `overlay_vaapi` and `overlay_qsv` would
    each need a separately uploaded subtitle stream and a test on real
    cards; this path works the same on every backend. A card's own
    overlay can follow once R4 has a card to test on.
  - **The cache.** The burned stream is in the ladder key only when
    there is one, so existing ladders keep their keys.
  - **Switching.** Choosing another track, or Off, asks for
    playback-info again and goes on from the playhead. That replaces
    the device's session, as any new plan does.
  - **Not yet:** sidecar picture tracks, which would need a second
    input. The auto-pick (P6) still picks text tracks only.
- **D88 — Mapping HDR to SDR (T4).** A video that is converted
  (T2) and is HDR is mapped to 8-bit SDR BT.709 before the split, on
  the CPU, on every backend. Without a working tone mapper, HDR stays
  refused, and the refusal says so.
  - **The order.** T1's probe tests each mapper on a second of a
    generated picture marked as PQ: `libplacebo` on a Vulkan device
    of its own (`-init_hw_device vulkan=pl`), then `zscale` with
    `tonemap` on the CPU. The plan takes the first that passed.
    Beside a VA-API or QSV device the graph uses zscale, so the two
    devices don't meet in one graph. The cards' own filters
    (`tonemap_cuda`, `tonemap_opencl`, `tonemap_vaapi`) aren't used:
    like D87's overlay, each needs a test on a real card, and this
    path works the same on every backend. They can follow with R4.
  - **The filter.** The source's colour is marked on the frames first
    (`setparams`: BT.2020, the source's transfer, limited range),
    because a file that doesn't tag it is otherwise read as BT.709.
    The picture is made smaller before it is mapped, to the largest
    size sent (2026-12-27, R25-16 and R25-54): mapping at 4K fell
    behind the viewer.
    zscale goes through linear light (`npl=100`) and maps with
    `mobius`, which keeps SDR-range colours as they are and rolls off
    the highlights. On a 203-nit PQ copy of a test picture whose SDR
    mean luma is 128, mobius gives about 120, hable 97 (too dark),
    and reading the PQ unmapped 112 with flat contrast. libplacebo,
    on this orb's software Vulkan (lavapipe), gave 155–164, brighter
    than the source. It is first because TODO's order says so, but
    that brightness is unchecked on a real GPU.
  - **What maps.** HDR10 and HLG; Dolby Vision whose base layer is
    HDR10 (compatibility ids 1 and 6) or HLG (4), mapped from that
    layer. Profile 5, and Dolby Vision whose base layer is SDR or
    unknown, stay refused: "it has no HDR10 or HLG picture to map
    from". No profile 5 sample was at hand to check whether
    libplacebo maps it correctly, so it isn't assumed to.
  - **The card's decoder** isn't used while mapping, as with a burn
    (D87): the frames must be on the CPU.
  - **The cache.** The tone map is in the ladder key only when there
    is one, so existing ladders keep their keys.
  - **Logged** per session ("tonemap = zscale from smpte2084") and
    per probe (each mapper's result). The sentence says "Parlour is
    converting it to H.264 and mapping its HDR to SDR."
  - **Not changed:** a client that shows the HDR and decodes the
    codec plays it as before, without mapping.
- **D89 — Off-peak conversions (T14).** Off by default. Set
  `PARLOUR_PRETRANSCODE_UTC=23-05` and restart to run one Postgres
  batch per window, from 23:00 UTC until 05:00 exclusive. Both hours
  must be distinct and in 0–23. The worker considers up to 48 distinct
  items: unfinished first, then next episodes, then additions from the
  past week, newest first within each group.
  - Prepare the full ladder for an 8-bit H.264 browser, default audio,
    no burn. Other language choices or plans can need a different key.
  - Only start on an idle converter with a measured budget that fits
    every rung. Reserve the estimated full video below 90% of the cache
    limit and keep the disk floor and headroom. Stop background work
    when a viewer takes over or the window ends. Keep completed segments.
- **D90 — Scrub thumbnails (T28).** One 320 px wide frame every 10 s,
  tiled 10 × 10 to a JPEG sheet (`-q:v 5`), so a two-hour film is 720
  thumbnails on 8 sheets of a few hundred KB each.
  - **Made from keyframes only** (`-skip_frame nokey`): a whole film
    costs a fraction of a transcode, and each tile is the keyframe at or
    before its time rather than the exact frame. HDR is mapped with
    zscale (D88) on the CPU; HDR with no working mapper gets no sheets
    rather than washed-out ones.
  - **When.** A `trickplay` job runs in T14's window
    (`PARLOUR_PRETRANSCODE_UTC`), after the pre-transcode job, over every
    available video file without sheets, newest first. It stops at the
    window's end or when a viewer starts a conversion. The card isn't
    used, so T11's budget isn't touched. Off when the window is unset.
  - **The cache.** A kind of its own, `trickplay/<file id>/<key>/`,
    swept like the others. The key hashes the source's stamp, the
    recipe's version and the tone map. `index.json` is written last, so
    a folder without it is unfinished and made again.
  - **Served** at `/api/v1/trickplay/{file}/{key}/{name}` with the stream
    token. Playback-info's `trickplay` lists the index and the sheets'
    addresses once they exist.
  - **The web player** shows its own scrub bar under the video only when
    a file has sheets: the browser's native timeline can't show what is
    under the pointer. Hovering shows the thumbnail and its time; a
    click or ←/→ seeks.
- **D91 — Additional HEVC variants (T17).** Only a report naming both
  H.264 and HEVC in HLS and setting `hardware_hevc: true` opts in.
  The web uses MediaCapabilities' supported, smooth and power-efficient
  answers together as a proxy. A missing answer leaves H.264 alone.
  - Software conversions append x265 Main 4.1 (`hvc1`) after the AVC
    sizes, sharing sound and segment boundaries. The probe must encode
    successfully. T11 counts each extra size against the measured pixel
    budget. That rate measures x264, so it can overestimate x265 speed.
  - Equal peak caps keep an AVC counterpart under any upload share.
    Start on AVC and drop HEVC first under pressure. Card encoders and
    off-peak ladders stay AVC pending separate throughput tests.
- **D92 — TV browser mode (T16).** A bookmark (`/?tv=1`, off with
  `/?tv=0`) avoids guessing from screen size or user agent. Remember it
  in this browser. Reserve arrows for focus, preserving horizontal editing
  and scrubbing. For hls.js use 12 s ahead, 24 s maximum, 6 s behind and
  a 24 MB target. These are buffering hints, not a process memory limit.
  Keep desktop T15 settings until opted in. Native playback owns its buffers.
- **D93 — Server identity follows the database (N11).** A migration
  assigns a UUID once. `GET /api/v1/server/identity` exposes just
  `server_id`. A database restore preserves it; a library import does
  not copy it. `GET /api/v1/server/addresses` requires sign-in and
  returns configured `lan`, `tailnet` and `public` URLs or null. The
  ID groups known addresses, never authenticates a host or replaces TLS.
- **D94 — Android phone connections (N1–N3).** Save one device sign-in
  per entered HTTPS origin in Android Keystore-backed preferences. Skip
  plaintext alternatives and redirects. Probe identity before using an
  alternate configured by the signed-in server. Replan on a new origin
  rather than forwarding a media URL. The optional `max_width` and
  `max_height` pair describes a decoder envelope independent of orientation.
  A larger source needs conversion; remove oversized rungs before choosing
  the encoder's subset. Missing limits preserve earlier choices.
- **D95 — Phone adaptive playback (R9, N7).** The debug and release
  runtime lock pins Media3 1.6.1. Its [published sources](https://dl.google.com/dl/android/maven2/androidx/media3/media3-exoplayer/1.6.1/media3-exoplayer-1.6.1-sources.jar)
  set `DefaultLoadControl` to 50/50 s, start/restart to 1/2 s and time
  priority off. Use 50/120 s with time priority so the byte target cannot
  stop loading below the minimum. The maximum is a ceiling, not a guarantee.
  Start at 2.5 s and restart after a stall at 5 s. Keep the stock bandwidth
  meter and adaptive selection (70% bandwidth fraction, 10/25 s quality
  increase/decrease thresholds).
  Apply the decoder size from the playback request to the selector. On
  cellular prefer video at or below 4 Mb/s to leave room for a 3 Mb/s
  720p rendition. Restore unlimited bitrate on Wi-Fi. Keep Media3's
  fallback when no track fits: a single direct file can exceed the target.
  This policy does not request a transcode or limit total network usage.
- **D96 — Fire TV (N8).** Keep the mobile application ID and give the TV
  flavour its own `.tv` suffix and Leanback launcher. Share sign-in, data
  and playback, with Compose for TV cards only in the TV build. On sets
  with 1–2 GB RAM, prefer a 32 MiB Media3 sample buffer target over the
  phone's time priority. Use 15/45 s loading thresholds and the same
  2.5/5 s start/recovery thresholds. This target excludes decoder and
  artwork memory; check the whole app on hardware.
- **D97 — Recommendation inputs (REC1–2).** Keep the first ranked TMDB
  pages together per title so one replacement covers both lists, keywords
  and vote count. A view exposes ranks and weights (1 recommendation,
  0.6 similar). Only a matching TMDB ID contributes. Check hourly for
  missing or week-old entries and refresh both trending windows daily.
  No profile data goes to TMDB. Without a key, local affinities still run.
  Use the 14-day grace period, episode roll-up, visible-catalogue rarity
  and per-kind normalisation in RECOMMENDATIONS §3. Coalesce changes per
  profile every 30 seconds and rebuild at startup and each UTC midnight.
  REC6 owns feedback writes and bundle policy; REC3 owns candidate scoring.
- **D98 — Ranking (REC3).** Replace scores alongside affinities, then
  recheck grants, ratings, availability, feedback and watch state on read.
  Use the Bayesian quality prior in RECOMMENDATIONS §3 with 200 votes.
  Reserve the library boost for Discover, where candidates can come from
  outside the library. Keep the existing item DTO for older clients.
  `GET /api/v1/recommendations` returns Home rows; `?seed=<uuid>` returns
  related titles with shared genres and people. Five positive titles unlock
  Top Picks. A recent watch can explain a related row before that threshold.
- **D99. Keep recommendation feedback local to each profile and server.**
  Carrying thumbs and dismissals would require a new bundle version and
  rules for matching titles across libraries. Keep the current format:
  imported profiles start without these signals. “Not interested” hides
  a title from recommendations indefinitely, but leaves it in search and
  the library so the viewer can select the same control again to undo it.
- **D100. Measure recommendation activity locally for 30 days.** Count
  titles served, not viewport exposure. Credit the most recent matching
  open within an hour of playback once, including episodes of a recommended
  series. Only admins see totals by row type. Exclude impressions from bundles.
  Compare quality weights 0, 0.5 and 1 offline. Keep 0.5 live until household
  results justify a change: small catalogues can score perfectly by chance.
- **D101. Store integration credentials under a separate host key.**
  Set `PARLOUR_INTEGRATION_KEY` to 32 random bytes encoded as base64
  (`openssl rand -base64 32`). Keep it outside the database and back it
  up separately. Changing it requires re-entering credentials. Server →
  Integrations tests the service before saving and binds AES-GCM ciphertext
  to the service and endpoint. Use HTTPS or a trusted private network.
  Prowlarr and qBittorrent checks never dispatch requests.
- **D102. Request one movie or individual numbered seasons.** External
  search requires an uncapped grant for that media type because the
  results lack reliable ratings. Default to manual approval and rolling
  limits of five films and ten seasons per account per 30 days. Declines
  release quota. Keep request ownership in Parlour: new adds send no
  tags or usernames, and updates preserve the service's existing tag IDs.
  An empty queue and missing file after 15 minutes means no releases for
  now. Retry after a day. I6 adds webhook and history reconciliation.
- **D103. Scope availability to the requesting profile and media type.**
  A matching import marks that movie or season available and queues scans
  of its profile's unrestricted libraries of that type. Service paths can
  differ from Parlour mounts, so never scan a path supplied by a webhook.
  Keep one dismissible alert per request. Ignore duplicate completions and
  late failures after availability. Startup checks up to 100 recent history
  records and ignores events older than the request.
- **D104. Books require manual release selection.** The book-only exception
  to D11 permits read-only Prowlarr searches. Parlour owns the request,
  an admin chooses the release, and qBittorrent handles delivery and status.
  Books share the single-title quota with movies but never auto-approve.
  Use only public, hash-addressable torrents and matching library roots.
  Never forward indexer links or credentials to the client or downloader.
- **D105. Discord grants profile access only.** An operator maps numeric
  Discord users in one guild to specific profiles. Recheck disabled accounts
  and PINs per command. Never create a web session or grant admin rights.
  Keep replies ephemeral. A title search alone must not place a TMDB request;
  the viewer selects the exact ID. Books always need manual review (D104).

## 2026-12-21 — iPhone distribution (S2)

- **D106. The iPhone app ships through internal TestFlight only.**
  Testers are App Store Connect team users, up to 100, with Tailscale on
  their phones. No App Store listing, external testers or App Review:
  Apple's reviewers must reach a server, and every Parlour server stays
  tailnet-only, the test server included. Publishing later needs its own
  decision first: a built-in demo mode that plays without a server, or a
  public test server just for the review window.

## 2026-12-21 — MCP testing tools (R21-09)

- **D107. MCP tools stay narrow, local and split by context.**
  `parlour-mcp` runs over stdio on the operator's machine and calls one
  origin fixed at startup: HTTPS, or HTTP on loopback for tests. No tool
  takes a URL, path or method. The profile context uses a device token for
  a disposable test profile, so it can never act as an admin. The admin
  context uses a web session and offers only job status. Tools are added
  one route at a time; a write needs its own confirmation design (R21-10).
  Results drop credentials, media URLs and file paths. A route joins the
  read-only set only after a flow proves it writes nothing.
- **D108. An MCP write runs only on a named fixture, after the person
  confirms.** `playback_trial` and `scan_library` are listed only when
  the environment names their fixtures (`PARLOUR_MCP_PROFILE` with
  `PARLOUR_MCP_ITEMS`, or `PARLOUR_MCP_LIBRARIES`), and take only those
  IDs. Before the first request the server asks the person through the
  client's MCP elicitation, naming the server, the profile or library, the
  duration and the effects. Only an accepted `confirm: true` proceeds; a
  decline, a cancel, two minutes without an answer, or a client that
  cannot ask sends nothing. The model cannot confirm for the person. The
  write then checks that the server uses the same name for the fixture. A
  playback trial that got a plan always reports `stopped`, also when
  cancelled, stopped by an admin or when the client goes away. A scan
  cannot be stopped, so cancelling or a spent wait only stops following
  it. Import, moderation, downloads and anything that sends a message
  stay out.
- **D109. Hardware encoding checks wait for a capable card (R21-11).**
  The owner deferred the NVENC, VA-API, QSV and fallback rows on
  2026-12-21. Sullivan's only GPU is a GeForce GT 710 (Kepler) on
  `nouveau`: no current NVIDIA driver supports it, the image's FFmpeg
  needs a newer NVENC API than the last Kepler driver, and there is no
  Intel or AMD GPU. Sullivan encodes in software (137 Mpx/s measured).
  This corrects D48's premise that Sullivan's GeForce can run NVENC; the
  build order and backends stay. The rows reopen when a card with NVENC
  (GTX 16-series or newer) or Intel Arc or AMD graphics is installed, and
  The owner also deferred the two phone checks the same day: that the
  site does not load with Tailscale off, and that Now Playing shows the
  client's own address. Both run from a phone in a few minutes and need
  no code. Off-peak reuse is not deferred; it needs
  `PARLOUR_PRETRANSCODE_UTC`, which Sullivan does not set.
- **D110. Housekeeping limits and the nightly checks (review L6, L9).**
  - Finished jobs are deleted 30 days after they finish, by the nightly
    `purge_activity` job; queued and running jobs are never deleted.
    Nothing reads finished jobs older than seven days (failure notices).
  - A job keeps at most 100 errors: its first 99 and always its latest,
    so the reason it failed survives a noisy scan.
  - Four job kinds that nothing queued or ran are removed; old rows of
    those kinds still list and purge as text.
  - `cargo audit` and every DB flow run nightly, not per pull request:
    advisories appear without a code change, and the flows take most of
    an hour. `.cargo/audit.toml` ignores only advisories in crates the
    shipped server never builds (sqlx's unused SQLite driver; rustls 0.22
    under the optional Discord bot), each with its reason.
  - The image's health check curls `/healthz` on 127.0.0.1, so it
    assumes the default `PARLOUR_BIND` or a loopback address.
- **D111. Library listings page by the last item, not by a cursor
  (review L14).** `GET /libraries/{id}/items` takes `limit` (1–500) and
  `after`, the ID of the previous page's last item. The response stays a
  plain array, so clients that never send `limit` (the web page, which
  builds its filter lists from the whole library, and current apps) keep
  getting everything. Every sort is ordered by (key, sort title, id): the
  key reverses descending sorts and puts missing years and ratings last,
  so a page boundary inside ties neither skips nor repeats a title. A page
  shorter than `limit` is the last. An `after` the profile cannot see is
  refused with 400, and the client starts again.
- **D112. Subtitle copies: one run per track, a Windows-1252 guess, and
  freshness by date (review L4).** Requests for a track's WebVTT take
  turns per track, so the first makes the copy and the rest serve it. A
  sidecar whose bytes are not UTF-8 (and has no UTF-16 mark) is read as
  Windows-1252, which covers older Western SRT files; another legacy
  encoding, such as Cyrillic Windows-1251, comes out as the wrong letters
  rather than an error. A sidecar's copy is made again when the sidecar
  changed after the copy was made. The review asked for the sidecar's
  size and date in the cache key; the key stays the track id because the
  cache manager reads it as the copy's owner, and a stamped name would
  leave the old copies behind until a sweep. An edit that keeps the
  sidecar's old date (`rsync -a`, `touch -r`) is missed until the copy is
  swept. An extraction is stopped after 10
  minutes, so a stuck FFmpeg cannot hold a track's turn. Since D175 a run
  is for a whole file and has an hour.
- **D113. Sidecar subtitle formats come from the files (review L5).** The
  scan stores what a sidecar holds, not its extension. A `.sub` with an
  `.idx` beside it is one VobSub track, listed by the `.idx`, which is
  the file FFmpeg opens. A `.sub` alone is VobSub when its first 512
  bytes hold a zero byte (outside UTF-16 text), MicroDVD when its text
  starts with `{`, and SubViewer otherwise; the server names that reader
  to FFmpeg, which can't always tell from a short file. `.sup` is PGS. A
  track listed before this keeps its row and takes the format on the
  next scan. `.sbv` (YouTube's format) is no longer scanned, because
  FFmpeg has no reader for it; existing `.sbv` tracks drop on the next
  scan. Picture sidecars are listed with no address and can't be drawn
  in (T5 draws only tracks inside the file), so the picture-subtitle
  note counts only embedded tracks.
- **D114. Search reaches episodes, podcasts, channels and stations
  (review L11).** `GET /search` keeps `items` (top-level titles) and
  `people`, and adds four lists, so existing clients are unchanged:
  `episodes` (TV episodes by their own title, up to 30, with the show's
  title and poster as Next Up has them), `podcasts` (shows by title or
  author, up to 20), and `channels` and `stations` (Live TV and radio
  channels by name, up to 40 together). Each list uses the rule its own
  page uses: the library grant and rating limit for episodes; the grant
  and the profile's explicit setting for podcasts (D41); the grant and
  not hidden, or an admin, for channels and stations (LTV6). Podcast
  episodes, audiobook chapters and guide programmes are not searched.
  The Android phone and TV apps show `items`, `episodes`, `people` and
  `podcasts`.
  The rest can follow with their screens.
- **D115. The crates are documented as built, and the stubs go (review
  L8).** The first layout planned a crate per subsystem. In the code,
  each subsystem's request-time half grew in `server` beside the routes
  and state it shares, and its scan-time half in `catalog`; `db` holds
  only the pool and migrations, and each module keeps its own literal
  SQL. ARCHITECTURE §10 now describes that layering and which crate may
  use which, rather than planning a move: moving the queries into `db`
  or splitting `server` would churn most of the codebase for no change
  in behaviour. The `subtitles` and `integrations` crates were
  placeholders nothing used, so they are removed; subtitle and
  integration work lives where §10 says. `discord` stays as the
  optional bot. A new crate is added when a part needs a boundary the
  compiler enforces (as `playback` and `core` have no I/O), not to
  match a subsystem's name.
- **D116. `Show - 101 - Title` is season 1, episode 1, when its folder
  agrees (review M7).** All 164 such files in the owner's library belong
  to one show and carry their folder's season as the first digit (101 to
  103 in Season 1, 501 to 550 in Season 5, 001 and 002 in Season 0). The
  parser reads the number that way only directly inside a folder ending
  in `Season N`, and only when the first digit is N. Anything else stays
  as it was. The limit: a show numbered straight through, with more than
  100 episodes in one `Season 1` folder, would have its 101st read as
  episode 1. The library has none; `S01E101` names avoid it.
- **D117. A film whose name gives an episode moves there, with its
  history (review M7).** The owner agreed on 2026-12-22 that a scan may
  correct titles already in the library. `media_files.parse_version`
  makes a scan read an old name again, once. Only a film that becomes an
  episode moves; other titles keep their item, so a provider's title is
  never reset. The position, watched mark, plays, favourite, activity,
  playback measurements, manual skip times and date added move in the
  same transaction, and the film is deleted once it has no files. Where
  the episode has history, the later position wins, a watched mark or
  favourite on either stays, and plays are added. A film that held
  several files gives its history to the first by path, the only one that
  could play. Ratings don't move: only films and shows can be rated, and
  a thumb on one episode says little about its show. The item's id
  changes, so a player that has the old film open stops saving its
  position until it is opened again.
- **D118. A merge to main deploys to Sullivan.** Sullivan's daily update
  skips the owner's own images and expects their CI to roll them out, but
  Parlour's CI only published. So Sullivan stayed on the image of
  2026-12-21 while later merges waited for an unrelated full deploy. Now
  the publish job starts `update-parlour.yml` in `nuniesmith/sullivan`
  with the commit it built, as LifeOS does on freddy. That dumps the
  database (the newest 7 are kept), recreates only Parlour, and fails
  unless it is healthy on that commit. It never rolls back by itself: an
  older image refuses a database a newer one has migrated. A run whose
  commit is no longer the head of main leaves the rollout to the newer
  run. Each merge restarts Parlour, which interrupts anyone watching.
- **D119. Plain text with an `.nfo` ending isn't an error.** Release
  groups ship notes as `<video>.nfo`. Parlour refused each one as an NFO
  with no XML root, on every scan, which buries real errors. The owner
  agreed on 2026-12-22 to pass them over silently. A link-only NFO goes
  the same way, so one is no longer pointed out. Broken XML, another
  root element, and text in front of a root Parlour reads are still
  reported.
- **D120. The phone apps mirror the web UI, admin included; admin is the
  web's own pages.** The owner asked on 2026-12-22 for the mobile apps to
  match the web UI, with the admin interface in the iOS app. Everyday
  features get native screens. Admin opens the server's own `/admin` pages
  in a web view with their own sign-in, so the app has every admin page at
  once and never falls behind the web. Device tokens stay never admin
  (D57): a token has no expiry, while the web session ends after 30 days
  or on Sign out. The app offers admin only to accounts the sign-in names
  as admins, and to sign-ins saved before it kept the role; the server
  decides either way. Forget clears the admin sign-in, for every saved
  server. Android phones have the same screen. Fire TV leaves it out: the
  admin pages need a touch screen.
- **D121. A viewer can choose the audio track, and the iOS player follows
  the web's rules.** `playback-info` takes `?audio=<stream_index>`, which
  wins over the profile's language for that playback only. A track the
  file doesn't have leaves the usual choice, so an old choice never stops
  a video. Each track's remux now has its own folder
  (`remux/<file id>-a<place>`), because sharing one made a change wait for
  the running copy and took the file from anyone watching the other track.
  That costs disk space per track played, within the cache's budget (D58).
  On iOS a change keeps the playback session, so it counts no second play.
  Skipping, the next-episode card and "Still watching?" follow D22 to D24
  in shared Kotlin. The player starts with the profile's default captions,
  as the web does, instead of asking before every video. Captions are
  drawn by the app, so they don't show in picture-in-picture.
- **D122. Listening and video share one app on iOS.** D26 and D34 left
  open whether listening gets its own app. One app means one sign-in, one
  profile and one TestFlight build, and it matches the web UI, which the
  apps mirror (D120). Audiobooks come first; podcasts and the rest follow.
  Shared Kotlin (`BookPlayer.kt`) keeps the web player's rules: the place
  is saved every 15 s and on pause, and a session counts only time played.
  Swift only plays one file at a time. A video pauses the book and takes
  the lock screen; the book stays loaded and doesn't resume by itself.
  Speed is kept on the phone (D35).
- **D123. In the apps a podcast episode plays as a book of one file.** One
  player (`BookPlayer.kt`) keeps places, sessions, speed and sleep the same
  for both. The episode's own file decides its length, because publishers
  insert adverts after the feed is written. The server still finishes an
  episode against the feed's length, as for the web. A publisher's address
  is asked for over HTTPS even when the feed says HTTP, as browsers do for
  the web player. iOS 27.2 ignored its media-only exception for plain HTTP
  in testing, and switching off transport security for the whole app isn't
  worth it. Show notes are untrusted: the app keeps text and http(s) or
  mailto links and never loads anything they name. Android follows the same
  rules; Fire TV shows the links' text only, because it has no browser.
- **D124. An app changes only the profile it is using, and never a PIN.**
  Mirroring the web (D120) opened marks, ratings, recommendations, genre
  picks and `PATCH /profiles/{id}` to device tokens. On the web an account
  edits all its profiles. An app gets a 404 for any but its active one, and
  a 400 if it sends a PIN change, because otherwise a child's phone could
  take the PIN off a parent's profile. Making and deleting profiles also
  stay on the web. Settings are kept on the server, so a change on the
  phone shows on the web too. The iOS, Android and Fire TV apps follow the
  profile's Home rows but always show libraries at the top, because an app has
  no other way to browse them.
- **D125. An app can ask for titles; approving them stays with the web
  admin.** Discover, title search, seasons, requests, book requests and
  "Available" alerts are open to device tokens. The web lets an admin's
  session see every request; a token is never an admin (D57), so an app
  lists only its profile's, without the services' own error text. Limits
  and auto-approval count per account, the same from either. Admins get a
  button that opens the web's Requests page in the admin web view (D120).
  The app shows the server's own message when a request is refused, because
  it names the limit or what isn't set up. Posters come straight from
  TMDB's image server, as on the web, and never with the sign-in.
- **D126. An app watches Live TV and radio with its profile's own access.**
  The viewer routes for channels, the guide, programmes and stations are
  open to device tokens. An admin's web session sees hidden channels; a
  token is never an admin (D57), so an app doesn't. Radio favourites stay
  per profile. The iOS and tvOS players get their own live codec sets:
  H.264 with AAC, MP3, AC-3 or E-AC-3. Live segments are MPEG-TS, and
  Apple's player takes HEVC only in fMP4 and has no MPEG-2, so those are
  refused with the reason instead of showing a black screen. On the phone,
  pausing radio stops it, which frees the tuner; Play tunes in again. A
  stream that stops is asked for once more, at most once a minute, as on
  the web.
- **D127. The server names a library's filter choices for clients that
  page.** The web builds its genre, rating and year menus from the whole
  library, which it loads at once. An app loads 60 titles at a time (D111),
  so menus built the same way would miss most choices.
  `GET /libraries/{id}/filters` answers the types, genres, ratings and
  years of the titles the profile can see, under the same grant and rating
  cap as the list. A choice stays offered when another filter leaves it no
  titles, as on the web. The web page keeps its own menus.
- **D128. The Android player follows the same rules, and its own controls
  stay Media3's.** Skipping, the next-episode card and "Still watching?" run
  on the shared `PlayerGuide.kt` (D22 to D24). One coroutine
  (`Viewing.kt`) changes the stream, so a new episode, another audio track
  and a lost address can't overlap. A file played whole already carries every
  audio track, but a choice still asks for a new plan (D121), because the
  device may not decode that one. The first report waits until there is
  something to play, as on iOS, so leaving earlier counts no play. The countdown
  and automatic skips wait while the stream loads. Phones get
  picture-in-picture; off screen without it, the video pauses and no next
  episode starts. On Fire TV, Media3's controls come only with a key, so
  Skip and the card get the remote first. Another app's sound pauses the
  video.
- **D129. On Android a book belongs to the app, not to a screen.** Android
  can take the screen away while a book plays, so the player, its sign-in and
  its unsaved place live in one app-wide object (`Listening`), and a media
  service keeps the app running. The rules stay in the shared
  `BookPlayer.kt` (D122). Android sees a stand-in player holding only the
  current chapter: its notification, lock screen and headset buttons ask
  `BookPlayer`, which knows the other files and saves the place. The same
  profile can sign in again and its book goes on. Choosing another profile
  stops it. Since D173 it no longer waits for the last place to be saved,
  because a report names its profile. A video
  pauses the book, as on iOS; a phone call or another app's sound pauses it
  too. The shared calls name the client, so the server picks Android's formats.
- **D130. An Android device says itself which channels it can't decode.**
  Live channels are sent as they are, and Android devices differ in whether
  they decode HEVC, MPEG-2 or AC-3. The server can't know, so it doesn't refuse
  those, and the app asks the device's own decoders once the stream opens. When
  none fits, it names the codec instead of showing a black screen or playing
  without sound. The tuner stays taken until the server sees that nobody is
  watching; a refusal by the server (D126) would never have taken it. Live TV lets go of its channel when the app
  leaves the screen, except in picture-in-picture. Radio goes on, through the
  same app-wide player as books (D129): one book or station at a time.
- **D131. Parlour is open to testers and contributors, who run their own
  server.** Decided 2026-12-23: the design stage is over, so the README
  invites test results, feature requests and code. The owner's server stays
  private, with no public demo, and iOS builds stay in the Household
  TestFlight (D106). Testers used the image that `main` publishes until D192
  gave them numbered releases. The README names what hasn't run on real hardware
  until someone reports that it has.
- **D132. A payment block with a recipient Parlour can't read pays nobody.**
  P2.0-1 (2026-12-23). Shares are relative, so leaving one recipient out
  would hand its money to the others. The block is kept with no recipients,
  and an episode with such a block doesn't fall back to its show's, because
  the feed named someone else for it. Every Podcasting 2.0 tag is stored as
  the feed gave it, so a better reader can go back over it. That raw copy
  holds publisher addresses and is never answered (POD5, D52).
- **D133. The server reads transcripts into passages and keeps those, not the
  files.** P2.0-2 (2026-12-23). Publishers send five formats, some with a
  word an entry, so each file becomes one shape that every client can show
  and search can index. One format per language is fetched, because the
  others say the same thing, and once, because asking again for every
  episode costs publishers more than a late correction is worth. Old
  episodes are fetched too, since finding what was said years ago is the
  point of the search. Search matches words by their beginnings in every
  language instead of guessing each show's grammar.
- **D134. A file holding several episodes is one entry.** Decided by the
  owner 2026-12-23: `S01E01-E02` is "Episodes 1–2", and watching it marks
  both. Two entries would share a file, a resume position and skip times.
  The item stays episode 1 and `episode_number_end` holds the last, so its
  key, sidecars and NFOs are unchanged, and Next Up goes on from the last.
  A provider's titles and overviews for all of them are joined; without
  every title the file's own stays. The same change reads a folder that
  starts with a number as a title (`24 (2001)`), unless it is a bare number
  inside a show's folder. Existing titles are renamed in place where the
  item is certain, which keeps matches and ratings; files are only moved
  (D117) where several shows had been mixed. Series that are already matched
  aren't looked up again for this, because that could undo a manual match.
- **D135. A download is played from the device even when the server is there,
  and offline listening needs no sign-in.** Decided 2026-12-24, for the iOS
  app; follows the contract in `docs/API-AUDIO.md` §7. The kept files and the
  server's own answers for the page are stored together, so the page opens the
  same way with or without the server. A new version replaces the old one only
  once it is whole, and only when the listener asks. The sign-in screen opens a
  profile's downloads directly, because signing in needs the server. A profile
  with a PIN still asks for it, so the app keeps that PIN in the Keychain; the
  alternative was to leave a protected profile's downloads open or unusable
  offline. Places reached offline go through the replay, where the newer time
  wins, and never through the online write. Downloads use any connection,
  mobile data included. An episode the server hasn't downloaded can't be kept,
  because its publisher gives no hash to check it by (*D140: the server
  downloads it first*). Forget removes the
  server's downloads.
- **D136. Android's download manager fetches the downloads, and Fire TV has
  none.** Decided 2026-12-24; the rules are D135's, in the same `Keep.kt`. The
  download manager goes on while the app is gone, as iOS's transfers do, needs
  no new dependency, and shows Android's own notification. A service of ours
  would stop when Android stops the app. It writes to the app's shared-storage
  folder, so the app checks each file's SHA-256 while copying it into its own
  folder, and only then counts it; a large file briefly takes twice its size.
  The downloads belong to the app and not to a screen, like the player (D129).
  A TV stays where its server is.
- **D137 — DECIDED 2026-12-24 (owner): Parlour doesn't make transcripts.**
  An episode has a transcript when its feed provides one the Podcasting 2.0
  way (D133), and none otherwise. This replaces D55's Whisper pilot.
- **D138. An export is built in memory, and fails when it couldn't be
  imported.** Decided 2026-12-24, from measurements (`docs/IMPORT-EXPORT.md`
  §11, "Size"). Streaming the rows would save about 55 MB for half a second at
  Sullivan's size, and the import reads each document whole anyway. The
  measurement found something worse: past 512 MiB in one document, an export
  succeeded and the import then refused it. The writer now applies the
  reader's limit, so such an export or nightly backup fails and says why.
  Raising the limit is left until a server gets near it.
- **D139. Parlour runs on Oryx.** The owner decided on 2026-12-24 to move it
  from Sullivan for the RTX 3080 (Sullivan's GeForce GT 710 can't convert
  video, D109). This replaces D4's choice of host. The media stays on Sullivan and is
  mounted read-only over Samba; the database, artwork and cache are on Oryx's
  own disk. D118 still holds, with Oryx in Sullivan's place: the publish job
  starts `media-deploy.yml` in `nuniesmith/oryx`, which dumps the database
  before it recreates Parlour.
- **D140 — DECIDED 2026-12-24 (owner): any listener can keep any podcast
  episode, and an admin can turn that off per account.** Until now a phone
  could keep only what the server had already downloaded, and only an admin
  could start that (D32, D135). Now the app asks the server to download the
  episode first, then fetches it like any other, so the SHA-256 check stays.
  `users.podcast_downloads` is on by default; admins change it under
  **Server → Users**. Turned off, the account can still keep episodes the
  server has. Asking is its own request, because the app also reads manifests
  to look for newer versions, and that must not bring back a file retention
  removed. A show's "episodes to keep" still applies to these files. The bundle
  leaves the setting out, so an imported account starts with it on.
- **D141 — DECIDED 2026-12-24 (owner): how films and episodes are kept on a
  phone.** The owner accepted `docs/OFFLINE-VIDEO.md`: about 4.5 GB for two
  hours at most (5 Mb/s) and 720p when converted, one rule for everyone (D46);
  Wi-Fi only, with "Download now anyway"; single titles first, then "Download
  next 3 episodes"; iPhone first. On the server:
  - The app asks with `POST`, because it sends what it can play and because
    asking may start a copy. It must not ask only to look for a newer version.
  - One copy is made at a time, beside the viewers' own limit, so a download
    never takes a viewer's place. It goes on while the phone is away.
  - A copy stays 24 hours after its last use, whatever the cache's size limit.
    The free-space floor still wins (D62).
  - Its address lasts 24 hours, and still stops with the device or the grant.
  - The copy's index stays at the end of the file. Moving it would make FFmpeg
    rewrite the whole file without reporting progress, which looks like a
    stall, and a file on the phone's own disk doesn't need it.
- **D142. A place reached offline in a film is judged by when the position was
  set, not by when the row changed.** Decided 2026-12-24. `POST /sync/progress`
  now takes films and episodes of shows, under the rule books have (D33): the
  newer time wins. `user_data.updated_at` can't be that time, because a
  favourite moves it too, so `user_data.position_at` holds it. Watching and
  marking as watched or unwatched set it. As online, 90% counts as watched and
  watched stays watched. An offline viewing adds no play count and no Activity
  line. Existing rows start with their `updated_at`. An import does the same, so
  the bundle format doesn't change; an Emby import uses Emby's last-played time.
- **D143. How the iPhone keeps films and episodes.** Decided 2026-12-24, under
  D141.
  - HEVC is reported as playable only in the server's copy, never as an
    original. iOS refuses HEVC tagged `hev1`, the manifest doesn't say which tag
    a file has, and the quick copy always writes `hvc1`.
  - The player never draws captions stored inside a kept file. iOS turns them on
    by itself, even after the app deselects them. Parlour's own are drawn.
  - A title that needs a conversion leaves the Downloads list, and its page says
    why. There is nothing to try again until the server can convert.
  - A kept title plays from the device even when the server is there, and still
    reports to it.
- **D144. On Android, a large download stays in shared storage.** Decided
  2026-12-24; it narrows D136. The download manager can only write there, and
  copying a 4.5 GB film into the app's own folder would need twice its size. A
  file over 200 MB is checked and moved within the app's shared-storage folder.
  That is also the space Parlour always leaves free, so the copy of a smaller
  file fits. The rule goes by size, not by kind, so long audiobooks follow it
  too. On Android 10 and older, other apps with file access can see those files.
  The manifest lists the sounds in the file, so the player picks the right one
  in an original and can switch to the others.
- **D145. Which episodes "Download next 3 episodes" takes.** Decided
  2026-12-24, under D141. The server chooses, because only it knows what the
  profile watched on every device. It starts at the furthest episode the
  profile has started, or at the first, and takes the next three unwatched ones
  that have a file, in order and on into later seasons. As in Next Up, episodes
  skipped before that point aren't offered. Specials never are, because they
  have no place in the running order. An episode that can't be kept yet still
  counts as one of the three, and the show's page says why: taking the one after
  it would leave a gap in the story. Pressing the button again before watching
  any adds nothing. Downloads that run together share the free space: the ones
  first in the list get it.
- **D146. Films a phone can't keep as they are get converted.** Decided
  2026-12-24, under D141, after the owner measured Oryx: the RTX 3080 converts
  at 16 to 26 times playing speed, so a 43-minute episode takes about 2 minutes
  and a 146-minute film about 8.
  - The copy is made with the settings of a stream of that size: H.264, 720p at
    most, 4.5 Mb/s at most, stereo AAC, and HDR mapped to SDR. Nothing is made
    larger. It is the same for every phone, so one copy serves the household.
  - One runs at a time, in a slot of its own. Plain copies don't wait behind it.
  - It waits while any viewer's video is being converted, and stops when one
    starts. It then begins again, because FFmpeg can't resume a file. At these
    speeds that costs minutes.
  - When the card fails on a file, the CPU tries once.
  - The manifest says `converting` for all of this, so the apps already on
    phones work with it. `needs_conversion` now means this server can't: no
    working encoder, or HDR without a tone mapper.
- **D147. How music is catalogued and played.** Decided 2026-12-24, after the
  owner asked for full music support. `docs/MUSIC.md` describes it.
  - Albums and songs are `media_items`, as films and books are, so grants,
    likes, artwork, search and exports work the same way. Exports need format
    version 5 for the two new kinds.
  - Tags identify an album and a song, not the path. People rename and re-sort
    music folders far more often than films, and likes must survive that. The
    cost: retagging and moving a file between two scans makes it a new song.
  - Artists are split only at `;` and "feat.". Splitting at commas, slashes or
    "&" would break up more real names than it would separate.
  - The player says which of FLAC, Opus and Vorbis it can play, so a song is
    converted only when it must be. A copy has 128 kb/s per channel, twice a
    book's.
  - A song counts as played after half its length or 4 minutes. It has no resume
    position and no Activity line: an evening of music would bury everything
    else there.
  - Albums stay out of Home and the older search lists, because the apps
    already on phones can't open them.
- **D148. Scrub pictures in the apps.** Decided 2026-12-24, after the platform
  review ([gap G2](PLATFORMS.md)).
  - Android and Fire TV show D90's sheets above the player's own time bar.
    A sheet is unpacked whole, at two bytes a pixel (11 MB). Cutting out one
    tile would read the JPEG again on every move.
  - The iPhone gets none. Apple's player moves the video itself while the bar is
    dragged, and doesn't tell the app that it is being dragged. Showing sheets
    would take a player of our own, losing its picture-in-picture, AirPlay and
    accessibility. On a slow connection the video can lag behind the finger.
  - A download has no pictures: its manifest doesn't name them.
- **D149. Albums kept on a phone.** Decided 2026-12-24, extending D135 and D136.
  - An album is kept whole, as a book is, on any network. A song can't be kept
    alone: a page of half-kept albums would be harder to follow than it is worth.
  - Each song is the file the app would stream: the largest it can play as it
    is, or else the AAC copy. A FLAC album therefore takes as much room on the
    phone as on the server.
  - A kept song plays from the phone everywhere, also in a playlist or a queue
    with the server in reach.
  - Plays and likes made without the server are lost. Places in books are worth
    a queue of things to send; a play count isn't.
  - Fire TV has no downloads (D136).
- **D150. No gap between songs in the apps.** Decided 2026-12-24.
  - The app gives the device's own player the next song early, and the player
    goes on by itself. The app then moves its queue along and reports both songs.
  - The next song is given only once its address and AAC copy are ready.
    Otherwise it is loaded when the one before ends, with a short silence.
  - After a failure the rest of that song plays without a next one lined up,
    because the next one may be what failed.
  - The web keeps its gap. A browser's audio element can't join two files, and
    the ways around that decode whole songs in memory or rebuild the files.
- **D151. Live channels a player can't decode are converted.** Decided
  2026-12-24, ending D44's "no transcode" for live TV.
  - The server makes H.264 and AAC when the web player, an iPhone or the
    device's own decoder can't take the channel. What is already H.264, AAC or
    MP3 is copied.
  - The conversion reads the channel's own stream from the server's disk, not
    the provider. A channel takes one tuner however many watch it, and in
    whichever form.
  - It counts as a viewer's conversion, beside films. With no room, the viewer
    is told so at once: a live channel can't wait its turn.
  - A graphics card makes up to 1080p with a frame for each field, so sport
    stays smooth. The processor makes up to 720p, to keep up with the broadcast.
    The picture is always decoded on the processor, which copes better with a
    damaged broadcast.
  - Android and Fire TV find out for themselves that they can't decode a
    channel, and then ask for it converted, once.
  - Vorbis and FLAC radio is made AAC for everyone, since the server's stream
    can't hold it.
- **D152. Songs play equally loud.** Decided 2026-12-24.
  - The server measures every song itself (EBU R 128). It doesn't read loudness
    tags: ReplayGain has two scales that a file doesn't tell apart, and a
    library where some albums have tags and others don't would still be uneven.
  - Players turn songs down to −18 LUFS and never up. A browser can't go above
    full volume, and turning a song up can distort it. −18 is ReplayGain 2's
    level, below almost all modern music.
  - Songs of one album in a row share the album's gain, so an album sounds as it
    was made. The player decides this when a song starts, not when the queue
    changes, so the volume never moves in the middle of a song.
  - It is on by default, with a switch on each device, as speed is (D35).
  - Music only. Books, podcasts, radio and video keep their own level.
- **D153. Lyrics come from the household's own files.** Decided 2026-12-24.
  - An `.lrc` file beside the song comes first, then the song's tags. The file
    is easier to correct, and the only one a read-only library can be given.
  - The server reads them when asked and stores nothing. A scan does no more
    work, and an edited file shows at once. Lyrics can't be searched for.
  - No online lookup, as for titles and covers in music (D147). It would send
    what the household plays to another service.
  - They are shaped as a podcast's transcript, one passage for each line, so
    that the players mark and follow them by the same rule.
- **D154. How podcast payments are recorded.** Decided 2026-12-25, filling in
  D54.
  - The phone pays, then reports. The server can't check a report and doesn't
    claim to.
  - A recipient the wallet gave no answer about counts as unconfirmed, apart from
    failed. The money may have gone, so nothing sends it again by itself.
  - A payment outlives its show, and is kept when the profile has lost access to
    the show, because the money was spent either way. It then shows in that
    profile's own history only.
  - Export format version 6 carries payments by the phone's id, so the same
    payment never counts twice.
- **D155. How the apps pay a podcast.** Decided 2026-12-25, filling in D53.
  - The wallet's address is kept for one profile on one server, in the iPhone's
    Keychain or under Android's own key. It is never shown again, synced, exported
    or backed up, and goes when the saved server is forgotten.
  - Only NIP-44 encryption. The older NIP-04 doesn't show when a message was
    changed on its way, so a wallet that offers nothing else is refused.
  - Each share is written down before it is sent, and a share without a clear
    answer is never sent again. Paying a show twice is worse than leaving the
    listener to look in their wallet.
  - Every boost asks once more before it is sent, and one can't be over 1,000,000
    sats, which is taken for a slip of the finger.
  - A payment goes on when its page is closed.
  - Fire TV gets no wallet: it has no way to paste an address, and anyone in the
    room could spend.
  - The curve is libsecp256k1 (`fr.acinq.secp256k1`). The rest is small enough to
    keep here, and is checked against the 92 published NIP-44 vectors.
- **D156. Sats while listening are paid every ten minutes, up to a limit.**
  Decided 2026-12-25, filling in D53.
  - It is off for every show until the listener turns it on there, because it pays
    without asking.
  - Ten minutes at a time. A payment each minute would cost more in network fees
    than small shares are worth, and fill the history.
  - The limit counts what this phone sent, before each payment is made. Asking the
    server first would stop payments whenever it is slow, so two phones can each
    reach the limit. The wallet's own limit covers both.
  - A failed payment is dropped. Saving it up would send a large sum later, when
    nobody expects it.
- **D157. A date or a running number names an episode, in Shows libraries
  only.** Decided 2026-12-25, from `docs/EDITIONS-AND-PARTS.md`.
  - `Show - 2024-03-05` is season 2024, episode 305. The number only sorts it:
    every screen shows "5 Mar 2024". Only year-first dates are read, because
    05/03 is two different days.
  - A provider's record is found by the day the episode aired. Two episodes on
    one day can't be told apart: they share one entry, and only the first file
    by path plays.
  - `Show - 101 - Title` is episode 101 of the folder's season, or of season 1.
    One digit isn't enough: it is more often part of a title.
  - In a Movies library both still belong to a film's title.
  - The date goes in its own column, `aired_on`. `air_date` is what a provider or
    a sidecar says, and can be there for any episode.
- **D158. An edition is a choice on one film.** Decided 2026-12-25, from
  `docs/EDITIONS-AND-PARTS.md`.
  - A film has one page, one watched mark and one place, whichever edition plays.
    The server returns to the edition last played, then to the plain film.
  - A phrase such as "Final Cut" counts only after the year in a film's name, so
    the film *Final Cut (2022)* keeps its title. An episode needs the
    `{edition-…}` tag, because its own title may be such a phrase.
  - Two copies of one edition are never offered as a choice (D46). The server
    takes the largest picture the device plays unconverted.
  - Another edition starts from the beginning. Its place replaces the old one as
    soon as it plays, because a film has one place.
  - Skip times come from the main file. An edition whose length differs by more
    than two seconds gets none, rather than wrong ones.
- **D159. A film in parts plays as one film.** Decided 2026-12-25, from
  `docs/EDITIONS-AND-PARTS.md`.
  - `cd1`, `disc 1`, `part 1` and the like count only after the year or the
    episode's number, and only when the folder has parts 1 and 2 of the same
    name. "Part 2" is too often the end of a title.
  - The saved place is counted from the start of the whole film, and the server
    works it out from the file a player names. So the film has one place, and is
    watched only near its real end.
  - An app that knows nothing of parts stops after part 1, and Play opens part 2.
    It isn't offered the next episode before the last part.
  - When a part goes missing the film keeps its title and place, and plays what
    is there. Renaming it would lose its history over a disk that comes back.
  - Skip buttons are left out, and phones can't keep a film in parts: the apps
    keep one file per film.
- **D160. A phone keeps the edition you chose, and plays it first.** Decided
  2026-12-25, with editions and parts in the apps.
  - The choice sits beside Play on iPhone, Android and Fire TV, and Download
    keeps the chosen edition. A film's page opens on the edition that is on the
    phone, else on the one last played.
  - Choosing another edition streams it. Without the server there is no choice:
    what is on the phone plays.
  - A place reached offline names its file, so the server measures it by that
    edition's length and returns to it. Without a file, as from an older app, it
    is measured by the file last played, else the main one, and no longer by the
    longest.
  - The next part starts by itself with the same sound, also with autoplay
    off, and doesn't count towards "Still watching?".
- **D161. Podcast people are shown by name and role only.** Decided 2026-12-25.
  - A show's and an episode's page say who the feed names, such as "With Ann
    Field (host), Mara Finch (guest)", on the web and in every app. An episode
    that names nobody shows the show's people. It is read from the tags already
    stored (D51), so older episodes have it too.
  - The feed's links to people and their pictures stay out of API answers. They
    are publisher addresses, and D52 allows only support links and payments.
  - Live episodes and alternate versions wait for a count of the owner's shows.
    Of eight public feeds checked, seven name people, two list a live episode
    and five have alternate versions of some episodes.
- **D162. The phone apps have a tab bar and one Settings page.** Decided
  2026-12-25, from the owner's recording of the Emby app he is moving from. Only
  its layout is followed; icons, colours and words are Parlour's own.
  - The tabs are Home, Search, Live TV (for a profile that has it), Downloads and
    Settings. Tapping a tab starts it afresh, and Home lies under all of them.
  - Settings lists the profile's preferences, a page each, then requests and
    listening, then the web's admin pages for admins, by name. They stay the web's
    own pages (D120).
  - Continue watching shows wide pictures with the place along the bottom. The
    server names the picture: the episode's still, else a backdrop.
  - Fire TV keeps its buttons on Home, because a remote would have to cross the
    whole page to reach a bar at the bottom.
- **D163. A library shows what is left to watch.** Decided 2026-12-25.
  - A watched film, episode, season or series has a tick on its picture. A
    series or season with episodes left shows how many. The web and every app
    show the same.
  - A series or season is watched when no available episode is left, whatever
    its own mark says, and **Unwatched only** follows that. So a new episode
    brings a finished show back. An episode whose file is gone doesn't count.
  - The letters down the side go with the title order only. In the apps a letter
    starts the list there (`from` on a library's items), because they load 60
    titles at a time. The web already has the whole list and scrolls to it. Fire
    TV has a **Letter** filter instead: a remote would have to cross every row
    to reach the side.
  - A season lists its episodes with their stills, length and place.
- **D164. Home shows what is on Live TV now.** Decided 2026-12-25.
  - **On now** is a Home row like the others: it can be moved and hidden. By
    default it follows Next up; a profile that has arranged its Home gets it
    last.
  - It holds the first 20 channels with a programme on, in channel order, and is
    asked for every minute while Home is open. Channels without a guide are left
    out, because the row would have nothing to say about them.
  - An admin sees what the profile was granted, without hidden channels, as in
    Home's other rows.
- **D165. A show or season can be marked as a whole, and its page leads with its
  picture.** Decided 2026-12-25.
  - **Watched** on a show or season marks every episode in it, also those whose
    file is gone. The mark is kept on the episodes only, so D163's counts stay
    right when a new one arrives. It asks first, because it ticks episodes nobody
    saw. Taking it away starts every episode from the beginning.
  - A title's wide picture lies behind the top of its page: its backdrop, else an
    episode's still. Its marks and ratings are one row under Play. The web and
    every app show the same.
  - **Favourites** is one more filter on a library, not a page of its own.
  - On phones, rows of pictures run to the screen's edge. Fire TV keeps a margin,
    because some screens cut their edge off.
- **D166. A picture is sent at the size it is shown.** Decided 2026-12-25.
  - `?v=w300` (a tile), `w780` (a card or a large cover) or `w1280` (behind a
    page) on an item's artwork asks for a copy no wider than that. The `w300`
    posters TMDB gave are used where they are cached. FFmpeg makes every other
    copy the first time a page asks for it. Copies are kept in the artwork folder,
    never beside the media. A backdrop from TMDB is 0.3 to 1.6 MB, and about
    60 kB as `w780`.
  - Podcast artwork is sent at most 780 pixels wide, whatever the publisher made.
  - Artwork comes with an `ETag` and `no-cache`: browsers and apps keep it, and ask
    each time whether it changed. So a new match shows at once. The phone apps
    keep up to 100 MB of pictures between runs, and no other answers.
- **D167. Home is the same page on the web and in every app.** Decided
  2026-12-25.
  - The rows, their order, tiles, icons and colours are the same. A library's
    tile has its kind's colour and icon, a backdrop if a title has one, and how
    much it holds. A › after a row's heading means that it opens the page the row
    is a part of.
  - A phone has no room for the web's sidebar. So Discover and Requests are on
    Home, the profile's picture in the corner opens Settings, and a profile that
    hides **Libraries** finds them under Search.
  - Home has no Refresh button. Pulling it down loads it again, and so does
    coming back to the app after five minutes. The apps ask for what is on now
    only while they are in view.
  - Fire TV keeps Search, Discover, Requests and the libraries first, whatever
    the profile chose, because it has no other way to them.
  - Parlour is always dark, so the iPhone's keyboard and the browser's own
    controls are too.
- **D168. Every page is laid out and worded the same on the web and in every
  app.** Decided 2026-12-25.
  - A list's choices are pills, amber once chosen: its views or orders first,
    then its filters. A filter with many values is a pill that opens a list, named
    by what it filters until something is chosen.
  - A page has one amber button, for what the page is about. Its other buttons are
    dark, and one that deletes is red. What a row offers besides opening or
    playing is behind its ⋯.
  - An audiobooks library has the same views everywhere: Home, Books, Series,
    Authors and Collections.
  - Lengths read "1 h 42 min" and release dates "20 Dec 2026". A title without a
    picture shows its first letter.
  - Preferences save as they are chosen. Only text has a Save button.
  - The apps' Settings have a row for switching profile and one for changing
    server. A book that plays goes on until another profile is chosen; then its
    place is saved for the one who heard it. Downloads stay with their profile.
  - Some differences stay. The web keeps its sidebar and the thumbs under its
    posters (D50). Fire TV opens a row's ⋯ as a dialog, which a remote walks more
    easily, and leaves it off Continue listening, because the book's page has the
    same buttons.
- **D169. Next up has one tile for each show.** Decided 2026-12-25, in the full
  review. It is the episode after the furthest one the profile has watched that
  has a file, so an episode skipped before that isn't offered (as in D145). The
  show watched last comes first, twelve at most. Specials never lead: they have no
  place in the running order. Postgres's `jit` is off for Parlour's connections,
  because compiling a page's query took longer than running it.
- **D170. An app says what the device's video chip decodes.** Decided 2026-12-25,
  in the full review. This is about films on Android and Fire TV.
  - Android lists decoders of its own beside the chip's. They run on the processor
    and are too slow for a film, so they don't count. H.264 is the exception on a
    device without any chip for it.
  - The app also reports 10-bit decoding, the HDR formats the screen shows, and the
    largest picture any of its chips takes. A 4K HDR film then goes out as it is.
  - A chip can still refuse a film it claims. The app then asks once for H.264 and
    AAC, goes on from the same place, and stays with that until the player closes.
- **D171. A title stays the same one when its files are renamed, moved, replaced
  or read again.** Decided 2026-12-26, in the full review. What stays is
  everyone's marks, places, favourites and playlists, and the provider's match.
  - A file that is gone and a new one of the same size and date are one file, for
    films, shows, music and books. A better copy of a film or episode belongs to
    the title it replaces: what a file name says about quality isn't part of the
    title.
  - When all files of a film or show give another name, the title takes that name.
    A matched one whose files were renamed to something else is looked up as a new
    title, because that is how a wrong match is put right.
  - A matched title keeps its name and year when a file of it is replaced.
  - A file that read well before and can't be read now keeps what was read, and so
    does the whole of a book. One that never could be read is tried again once a
    day: a file that hangs the reader costs a minute each time.
  - A library is scanned once at a time. Titles under a folder that the library no
    longer has become unavailable, as deleted ones do.
  - Two album artists in one folder make two albums, also when they have one title.
    A book that is in two folders is the first one's.
  - Names that could be part of a title are still not read as numbers: `03 - Title`,
    `E03`, `Episode 3` after a show's name, `S01E16-S01E17` and a folder `Book 1`.
- **D172. A title keeps the record it is matched as until someone names another
  one.** Decided 2026-12-26, in the full review.
  - A new episode or **Match metadata** fetches the same record again. Only a title
    without a match is searched for.
  - Someone names another by fixing the match, with an id in a sidecar, an NFO, the
    name of a film or the folder of a show, or by renaming the files to another
    title. A sidecar counts before an NFO, and an NFO before a name. An admin's fix
    counts before all of them, until one of them changes.
  - Nothing of the old record stays, least of all its age rating. What the new one
    doesn't say is unknown, and a child's profile doesn't see a title of unknown
    rating. The year and the episodes' titles are the file names' until it gives
    them.
  - An id the provider doesn't have says nothing: the next one counts, and then the
    search.
  - A show counts as looked up once all its seasons were fetched. One that was
    refused is looked up again after the next scan, and so is a refused picture. The
    pictures a title has stay until the new ones are here.
  - A provider has 20 seconds to answer, and three requests in a row without an
    answer end the job, because the scans wait for it.
- **D173. A request says whose page it is for.** Decided 2026-12-27, in the full
  review. The profile in use belongs to a browser's session or a device's sign-in,
  and it can change behind a page's back: in another tab, or when the answer to a
  choice gets lost. Places, marks and payments then went to whoever was chosen last.
  - The web and the apps name the profile in `X-Parlour-Profile`. The server answers
    as that profile or refuses with a 412, and never answers as another one. A
    request without a name works as before.
  - What plays keeps its profile until it stops, or until an hour after its last
    report. A film goes on in one tab while someone else is chosen in another, and
    its place is saved for the one who watches it. This is also so for a profile with
    a PIN: whoever entered it here may finish what plays.
  - On a refusal the web goes to the Home of the profile in use, and an app asks who
    is watching. What an app still had to send waits until that profile is chosen
    again.
  - A player saves a place only when it moved. A film that stands still says so in its
    reports (`moved: false`). Closing one that was paused hours ago then doesn't undo
    what another device did.
  - An app writes a place on the phone first, with the time it was reached. A place
    that couldn't be sent for 15 seconds goes out with that time, and the newest of
    all devices counts.
- **D174. Leaving a channel frees its tuner.** Decided 2026-12-28, in the full
  review. A channel used to keep its tuner for a minute after the last viewer left,
  so with one tuner every change of channel was refused.
  - It now ends about 10 seconds after the last viewer left, and at once when
    another channel of the same provider is opened. The 10 seconds are for a page
    that is loaded again and a station that is paused.
  - Someone has left when their player says so, when an admin stops them, or when
    they open another channel before this one played. Someone else on the channel
    keeps it, and so does another device of the same profile once it plays.
  - The next channel waits until the last one's connection is closed. This is also so
    when no limit is set here, because the provider may have one. Going back to a
    channel therefore starts it again.
  - A busy provider is asked again for 3 seconds before the viewer hears that all
    tuners are in use.
  - A player that vanishes without a word still holds the tuner for a minute, as does
    one that is closed before the channel plays.
- **D175. Captions inside a film come while the server reads it.** Decided
  2026-12-28, in the full review. Taking them out means reading the whole file, which
  is minutes for a large film. Phones gave up after 8 seconds and the server began
  again. Browsers didn't start the film until it was done.
  - One run takes out all the text tracks of a file (D112 had one for each). It ends
    when nobody has waited for a minute, or after an hour. One that failed isn't
    tried again for 10 minutes.
  - Whoever asks meanwhile gets the captions as they are read. The web and the iPhone
    show them right away, Android and Fire TV once all are there. After a jump ahead
    they come when the server has read that far. All this is only so the first time.
  - A line that can't be read is left out. It doesn't cost the film's other tracks.
  - The web turns captions on once the film plays, and asks for no other track.
  - A download is ready when its captions are. If the server can't read them, the
    phone gets the film without, and its page says so.
- **D176. A film that breaks off is asked for again, and the iPhone says what it
  plays.** Decided 2026-12-28, in the full review.
  - The server ends a conversion that nobody has watched for two minutes. After such a
    pause the apps ask for the film again and go on from the same place, or from the
    place the viewer jumped to.
  - A film that breaks off twice within 100 seconds and gets no further isn't asked for
    a third time in the same way. The iPhone then asks for H.264 and AAC, which every
    phone plays. Android and Fire TV try the server's other address. After that the
    player says that it can't go on.
  - The iPhone gets HEVC, 10-bit and HDR pictures and Dolby sound as they are, where it
    decodes them. On a mobile network or a hotspot it has HEVC films converted as
    before, because only those come in several sizes and follow the connection.
  - While the server still prepares a film, the iPhone shows the length from the
    library. A jump past the part that is ready stops at its end, and the player says
    that the rest is still being prepared.
- **D177. A download goes on where it stopped, and plays while the server is in
  trouble.** Decided 2026-12-28, in the full review.
  - The server names each file in its `ETag` by its size and the time it was last
    written. An interrupted download goes on with the same file, and begins again when
    the file has changed. The SHA-256 still decides whether it is kept.
  - What is on the phone stands in for any answer the server can't give: none at all,
    an error, or a sign-in it no longer takes. Two answers do count: the title is no
    longer there, or someone else is watching (D173).
  - When the list of downloads on a phone is damaged, the downloads are removed,
    because nothing else says what the files are. The places reached in them stay and
    are still sent. The Downloads page says what happened.
  - A book goes on playing while its download is updated: the next file it opens is a
    new one, at the same place in the book. If the download is removed, it streams.
- **D178. The web says when the server is away, and waits for it.** Decided
  2026-12-28, in the full review. Every merge starts the server again (D118), which
  takes about 15 seconds.
  - A request that nothing answers says "Parlour can't be reached." where a refusal
    would show. A page that asks again and again keeps the list it has.
  - Live TV and radio ask for a minute and then go on by themselves. Films have their
    own way back (D65).
  - A book's or an episode's place counts as saved once the server says so. Until then
    pausing, or leaving the page, sends it again with the time it was reached.
  - When a sign-in has ended, every page shows a line with **Sign in again**. It doesn't
    go there by itself, because a film may be playing or a form half filled in.
- **D179. The apps wait for the server too, and a phone's wrong clock loses
  nothing.** Decided 2026-12-28, in the full review.
  - Live TV and radio in the apps ask for a minute when the server is away, and then
    go on by themselves, as on the web (D178). They used to ask once, so every update
    of the server ended them.
  - A time from a phone whose clock runs fast counts as the moment the server hears
    it. This is so for places, listening and payments. Before, a time more than five
    minutes ahead was refused, and the place was lost. With its own time it would win
    against every later one. A listen keeps its length.
  - The first report of a film goes on until it is answered, and the next ones wait
    for it. On a slow connection one viewing then counts once.
  - The limit for sats while listening (D156) is counted for each month by itself.
    Setting the phone's date to another month and back doesn't start it again.
- **D180. Back on the web finds a page as it was left.** Decided 2026-12-28, in the
  full review.
  - The browser keeps the place on every page, and in a library or a search also the
    words, filters and order, until its tab is closed. They aren't in the address, so
    a link to a library opens all of it.
  - A library of films or shows draws only the rows near the screen, which keeps
    10,000 titles quick. The browser's own Find sees only what is drawn. Parlour's
    Search finds the rest.
- **D181. Guesses are limited, addresses checked and paths kept back everywhere.**
  Decided 2026-12-28, in the full review.
  - A wrong password counts against the account and, at sign-in, the address it comes
    from. A wrong PIN counts against the profile and the address. The web and the apps
    share these counts, and so do changing a name or password and adding a device. A
    try counts before it is checked, so many at once get no further than one after the
    other. A right one starts the count again.
  - Titles' pictures and the radio directory's stations must be at public addresses
    (D86). An import can name any address for a picture, and anyone can put a station
    in the directory. So a station from there is read once when it is added, as one
    given by its address is.
  - What an admin gives for Live TV and radio may be at home: a tuner, a playlist, a
    guide, a station's address. So may what a playlist or guide names, because a
    server at home names its logos there.
  - A title's page no longer says where its files and pictures lie on the server, only
    where a file is inside its library. Only an admin sees why a file couldn't be read.
  - An app plays a channel without an admin's rights, also on an admin's account
    (D57).
- **D182. What makes an episode or a channel the same one as before.** Decided
  2026-12-28, in the full review.
  - A podcast episode with a new guid is one the show has when its date and its audio
    address agree, or its date and its title. Without a date, both the address and the
    title must. The address alone did before, as in Audiobookshelf, but news bulletins
    keep one for every episode.
  - An admin can give a show the address its feed has moved to. The feed there must
    list at least one of the show's episodes. Those it lists keep their places and
    files.
  - A channel whose name and address are both new is known by its guide id only when
    no other channel of that playlist has the id. Some lists give one id to every
    channel they have no guide for (D43 (b)).
- **D183. A second viewing goes on where it stopped.** Decided 2026-12-28, in the full
  review.
  - A film or an episode seen before resumes where its last viewing stopped, and stays
    in Continue Watching until that viewing ends. It keeps its tick. After a viewing
    that got to the last tenth, it starts from the beginning, as before.
  - Marking a title watched puts its place back at the beginning, so it still takes the
    title off Continue Watching. Such a place was kept until now, and never used. A
    migration clears the old ones, or they would all come back. An export made before
    this still holds them.
- **D184. An import from Emby adds, and takes nothing away.** Decided 2026-12-28, while
  getting ready for the week without Emby (E4). People may use both servers while they
  move over, so an import can come after viewings here, and more than once.
  - A film or an episode goes on where its last viewing stopped, there or here. For Emby
    that is its last-played date, and here the time the place was set (D142). Without a
    date from Emby, the place here stays.
  - A watched mark or a favourite on either side stays, and the higher number of plays
    counts. So a title marked unwatched here is watched again after the next import, for
    as long as Emby has it so.
  - A show's favourite comes along. What was watched of a show is on its episodes.
  - A title removed from Emby's Continue Watching is in Parlour's again. Emby leaves it
    out of that one list, and says nothing about it on the title.
- **D185. Continue Watching has one tile a show.** Decided 2026-12-28, while getting
  ready for the week without Emby (E4), as Next up has since D169.
  - The tile is the episode watched last. Once that one is finished, the show leaves the
    row, and Next up has it. An episode left half seen before it keeps its place on the
    show's own page.
  - An episode in Continue Watching isn't in Next up as well, unless the profile hides
    the first of the two rows.
  - Emby has one tile a show too, and keeps the places of all the other episodes. An
    import would have put years of them in the row at once.
  - Off-peak conversions and the copies the cache holds on to follow the row. Off-peak
    now goes by when a title was watched. By when its row was last written, an import
    would make everything new.
- **D186. Everyone in a cast has a page.** Decided 2026-12-29. The owner asked for what
  Emby's film pages have that Parlour's lacked; this is the first of it.
  - The page lists what someone is in that the profile may open, newest first: films,
    shows, and the books they wrote or read. Someone in nothing it may open has no page,
    as search leaves them out (R25-32).
  - Pictures come from TMDB. The server fetches one when someone first looks at it, and
    keeps it. A phone never asks TMDB, and a cast nobody opens takes no room.
  - People are one row a name, as before. Two actors of one name share a page, with the
    first one's picture.
  - Titles matched before this learn their pictures from the refresh behind the
    recommendations, within the hour. It changes nothing else about a title.
- **D187. A film and its sequels are a collection.** Decided 2026-12-29, as the second of
  what Emby's film pages have that Parlour's lacked.
  - TMDB says which films belong together, so nobody has to keep these up. The collections
    of audiobooks that an admin makes (D35) are something else, and stay as they were.
  - A collection has the films the profile may open, from all of its libraries, in the
    order they came out. One film is no collection, nor are two copies of it, and then
    nothing names it: a child's profile doesn't learn what else is here (R25-32).
  - A library shows them beside its titles as soon as it has one. A film's page has a row
    of the others, and "More like this" leaves those out. Search finds a film by its
    collection's name, since few James Bond films say James Bond.
  - The poster is TMDB's, fetched when someone first looks, as a person's picture is
    (D186). Without one it is the first film's.
  - Films matched before this learn theirs from the refresh behind the recommendations,
    within the hour.
- **D188. Trailers and extras are on their film's or show's page.** Decided 2026-12-29, as
  the third of what Emby's film pages have that Parlour's lacked. Before, the scan
  skipped them.
  - An extra is a video in a folder such as `Extras`, `Trailers`, `Featurettes` or
    `Deleted Scenes`, or a file named `…-trailer`. The folder says what it is, and the
    file's name what it is called, without the film's own name.
  - A trailer belongs to the film it is named after. Any other extra belongs to the one
    film or show in its folder. Where several films share the folder nobody can tell
    whose it is, so the scan skips it and counts it, as it did all of them.
  - It plays at once from the row, the trailers first, and keeps its place and its tick.
    It is on no other list: not in search, Continue Watching, Latest or a library's
    count. It has its film's age limit.
  - Its picture is a frame from a fifth of the way in, made when someone first sees the
    row. Nobody publishes pictures of extras.
  - Parlour doesn't fetch trailers from YouTube. What plays is in the owner's own files.
  - An extra isn't offered as a download.
- **D189. A playlist of films and episodes takes them from every library.** Decided
  2026-12-29, as the fourth of what Emby has for films that Parlour lacked.
  - It belongs to no library, and every library of films or shows lists it. A playlist of
    books, podcast episodes or songs stays in its own library, as before (D35).
  - A season or a show adds those of its episodes that aren't in the list yet, the
    specials last. An episode that arrives later has to be added too.
  - Played from the list, a title is followed by the list's next one, a film as well as
    an episode, also when the profile has autoplay off. Nothing follows the last one.
    "Still watching?" asks as before (D24).
  - The player keeps the list it was opened with. A film in parts plays all of them
    first, and a title that has left the list goes on as it would outside it.
  - A title the profile may not open, or whose file is gone, isn't shown. It keeps its
    place for when it is back, as in the other playlists.
  - The apps don't show these offline, though a downloaded title still plays from
    Downloads.
- **D190. A phone, a tablet or a browser is the remote of a TV that has Parlour open.**
  Decided 2026-12-29. The owner asked for what Emby's cast button does.
  - The TV button lists the TVs that are on. Once one is chosen, Play on a film, an
    episode, an extra or a channel starts it there, with the edition and the playlist it
    was pressed with. A bar at the bottom, and a page of its own, pause it, move it, go to
    what follows and stop it.
  - Parlour's own app on the TV does the playing. Google's Cast was left out, because a
    Fire TV doesn't receive it.
  - Only the profile that is chosen on the TV sees it, or that it is on at all. The TV
    loads the title itself, so what may play there is decided where it always is.
  - A TV is on while Parlour is in view there. It keeps one request open, which the server
    answers with the next order. An order the TV hasn't done within five seconds is
    dropped, and the phone says so: nothing starts an hour later in an empty room.
  - Nothing is stored. After a restart of the server a TV is back with its next request.
    An app that is opened anew plays on the phone again.
  - Music, books, podcasts and radio start on the TV itself, because the queue belongs to
    the device that plays it. A phone can pause, move and stop them there.
  - Two phones can hold one TV. It does what they ask in turn.
  - Not in it: the volume, the captions and the language, which the TV's own remote
    changes, and waking a TV that sleeps.
- **D191. A card makes HEVC for a device whose chip plays it.** Decided 2026-12-29, for a
  sharper picture away from home (V6). Until now a card made two sizes, in H.264 (D77).
  - Such a device gets all five sizes in HEVC, each at three fifths of the bits. A
    connection of 3 Mb/s then carries 720p instead of 540p. Any other device gets the
    five sizes in H.264.
  - D91 had HEVC beside H.264 and never alone, and still does on the CPU. A card's film
    comes in one codec. Apple's rules for HLS ask that a player never has to change
    codec, hls.js stays with the one it starts on, and making both would take a card
    twice the encoders. A player that can't show the HEVC after all asks once more, and
    gets H.264.
  - A viewer gets at most half of the encoders that are free, but two while there are
    two. On a GeForce's twelve, four people who start at the same moment get five sizes,
    three, two and one, and a fifth is told to try again. At two sizes each that was the
    seventh. With fewer than five, the film keeps the size it starts on and its biggest
    (D72).
  - A conversion stops when it is two minutes ahead, and goes on later (D76). It then
    waits for its encoders when others have them, as the CPU's wait for a slot. The
    driver refuses one too many, and that would end somebody's film.
  - When the card fails, the CPU makes its own two sizes in H.264 (D78).
  - Off-peak copies (D89) are made in HEVC too, since most devices play it. Five sizes of
    it take the room that two in H.264 did. For a device that doesn't play it, the film
    is converted while it watches.
  - On a mobile network the iPhone now takes up to 3 Mb/s instead of 1.5, or it would
    stay at 540p. Android's limit was 4 already (D95).
  - Only films that need converting gain. One that is H.264 already goes out as it is, in
    one size, on a mobile network too. HEVC from an Intel or AMD GPU isn't built.
- **D192. Testers get numbered releases of images that `main` already published.** V7,
  2026-12-29. Until now everybody ran whatever `main` had last published (D131), so
  nobody could say which version they had, or stay on one that worked.
  - The number stands once, in the top `Cargo.toml`. The server shows it under Server →
    Dashboard and in `/healthz`.
  - Pushing the tag `v0.1.0` gives the image of that commit the names `0.1.0` and
    `latest`, and publishes its section of `CHANGELOG.md`. Nothing is built again, so a
    release has passed CI and has run on the owner's server.
  - `docker-compose.yml` takes `latest`, or what `PARLOUR_VERSION` names. It now also
    starts Parlour again after a crash or a reboot, so that a tester's server doesn't
    stay off until they notice. The owner's server has its own compose file and goes on
    following `main` (D118, D139).
  - Below 1.0 anything may change between two releases. The database only ever upgrades,
    so the notes ask for a backup first, and the README says how to restore it.
  - The apps aren't in it. An Android build that updates in place needs a signing key
    kept somewhere, which the owner hasn't decided on, and iOS stays in TestFlight (D106).
