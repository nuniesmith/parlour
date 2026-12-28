# Parlour Live TV: the admin guide and the API contract

*LTV9, written 2026-12-02 from the code on `main` at 69c9cf6, after
LTV1–LTV8 (PRs #63–#70).*

This page covers Live TV as LTV1–LTV8 built it, and internet radio as
LTV10 built it (Part 3, added 2026-12-02), and nothing beyond them.
It has three parts:
- **Part 1, the admin guide** (§1–§10). It covers setting Live TV up,
  what each choice does, what viewers see, and what the admin sees when
  something goes wrong.
- **Part 2, the API contract** (§11–§20). It lists every Live TV route,
  with its auth, its request and response shapes, the jobs, Activity
  kinds and notices, and the exact refusal sentences with their
  statuses.
- **Part 3, radio** (§21–§22, LTV10). FM stations as audio-only live
  sources: the admin guide and the radio routes.

- **Where this comes from.** The design record is `TODO.md`, Phase 13:
  the plan, LTV1–LTV8 with their Done notes and readings. The settled
  calls are **D42**, **D43** and **D44** in `docs/DECISIONS.md`.
  `docs/ARCHITECTURE.md` §7 ("Live TV is the other exception") gives the
  shape in brief. What a Live TV library carries in an export is
  `docs/IMPORT-EXPORT.md` §17.
- **Code first.** Every route, field, status and sentence below was read
  from `crates/server/src/livetv*.rs`, `crates/server/src/live_runner.rs`,
  `crates/server/src/playback.rs`, `crates/catalog/src/livetv_*.rs` and
  `crates/playback/src/lib.rs` on this branch. Each module's own comment
  is its rule-by-rule spec, and this page cites the module where a claim
  isn't obvious. Where the code and an earlier note differ, this page
  follows the code. The difference is listed in TODO.md, LTV9's Done
  note, for the review/fix loop.

**What the decisions settle**, quoted:
- **D42 (2026-11-29):** "Native M3U is the primary path", "Channel
  selection is optional", "XMLTV guide data is matched to channels, with
  a guide in the client". **Dispatcharr and/or HDHomeRun** are "optional
  extra inputs, never required". "**DVR is decided out.** Live TV is
  watch-live only: no recording, no DVR, no timeshift storage." "Live TV
  sources are set up by the admin when they are wanted. Nothing is
  auto-discovered or auto-enabled."
- **D43 (2026-12-01):** "Each source has its own cron schedule, run on
  the existing tick … plus a 'refresh now'". The guide and playlist
  refreshes both default to daily. An entry is the same entry by
  "`tvg-id` when present, else the name within its group, with the URL
  as the second match". New entries "follow the source's mode". Removed
  entries are marked unavailable and kept, and "a failed or empty fetch
  removes nothing". "The new URL applies from the next start or
  reconnect."
- **D44 (2026-12-01):** "The server handles the stream end to end:
  `ffmpeg -c copy` from the channel into a live, sliding-window HLS
  stream, one per channel, shared by its viewers and served under a
  channel token. Clients get HLS. **The first build has no direct
  path**".

Contents:
- Part 1 — the admin guide
  1. [From nothing to watching](#1-from-nothing-to-watching)
  2. [The library and who sees it](#2-the-library-and-who-sees-it)
  3. [Sources: playlists, tuners and the Dispatcharr preset](#3-sources-playlists-tuners-and-the-dispatcharr-preset)
  4. [Choosing channels](#4-choosing-channels)
  5. [Editing channels](#5-editing-channels)
  6. [The guide (XMLTV)](#6-the-guide-xmltv)
  7. [Refresh: schedules, "refresh now", uploads and failures](#7-refresh-schedules-refresh-now-uploads-and-failures)
  8. [What a viewer sees](#8-what-a-viewer-sees)
  9. [How a channel plays](#9-how-a-channel-plays)
  10. [What can go wrong, and what the admin sees](#10-what-can-go-wrong-and-what-the-admin-sees)
- Part 2 — the API contract
  11. [Conventions](#11-conventions)
  12. [Admin: sources](#12-admin-sources)
  13. [Admin: selection and channels](#13-admin-selection-and-channels)
  14. [Admin: the guide](#14-admin-the-guide)
  15. [Admin: the Dispatcharr preset](#15-admin-the-dispatcharr-preset)
  16. [Viewer routes](#16-viewer-routes)
  17. [Playback: playback-info, the HLS and the sessions](#17-playback-playback-info-the-hls-and-the-sessions)
  18. [Jobs, Activity and notices](#18-jobs-activity-and-notices)
  19. [Refusal sentences, by status](#19-refusal-sentences-by-status)
  20. [What is not there](#20-what-is-not-there)
- Part 3 — radio (LTV10)
  21. [Radio: the admin guide](#21-radio-the-admin-guide)
  22. [Radio: the API contract](#22-radio-the-api-contract)

---

# Part 1 — the admin guide

## 1. From nothing to watching

This is the Phase 13 "Done when", step by step, with the section that
explains each step. Nothing on this list happens unless the admin does
it.

1. **Make a Live TV library.** Go to Server → Library and add a library
   of kind **Live TV (no folders)**. It has no folders, and the form
   hides the folder box for it (§2). *Before the review/fix loop
   (2026-12-02) the form had no Live TV kind and offered a "Mixed" the
   server refuses; LTV10 discrepancy 1, fixed.*
2. **Grant it.** Go to Server → Users → Library access and give each
   profile that should watch a grant to the library (§2). An admin
   watches without one.
3. **Add a playlist.** Go to Server → Live TV → Add a source → "An M3U
   playlist". Give a name and the provider's address, and choose
   **which channels it carries** (§3, §4):
   - "Every channel it lists, new ones included" (`all`) makes a
     channel of every entry on the first refresh.
   - "Only the channels I tick" (`chosen`) lists the entries and carries
     nothing until the admin ticks them on the source's page (§4).

   The first refresh runs as soon as the source is added.
4. **Add a guide.** Go to Server → Live TV → Guide (XMLTV) → Add an
   XMLTV guide. Give its address, or press "Suggest from my playlists"
   and take one the playlist names (§6). Its first refresh matches the
   channels to it: by `tvg-id`, then by name.
5. **Watch.** A profile with the grant sees **Live TV** in the sidebar,
   with Channels and Guide. It picks a channel from either one, and the
   live player opens at `/watch/live/{id}` and plays it (§8, §9).

**What is never set up on its own** (D42 (f)):
- A Live TV library starts with no source, no guide and no channel.
- A playlist's own guide address (`url-tvg`) is only *offered* as a
  suggestion (§6).
- A tuner is reached only at the address the admin types (no network
  search, §3.2).
- Dispatcharr is never asked anything beyond the two links the admin
  gives (§3.3).
- A tuner's favourites tick nothing by themselves (§4).

**Nothing is recorded** (D42 (e)). A live channel's only storage is the
runner's scratch folder, `<cache>/live/<channel>/<run>`. It holds the
24-second window, which is deleted as it slides and removed when the
run ends (§9).

## 2. The library and who sees it

- **The kind.** `livetv` is a library kind of its own (LTV1). A Live TV
  library has no root folders: the library API refuses folders for it
  ("a Live TV library has no folders: its channels come from its
  sources"). A library's kind can't be changed to or from `livetv`
  ("a library can't change to or from livetv; create a new library
  instead"). The scanner leaves it alone.
- **Access is the normal library grant**, with no per-channel access.
  These all follow one rule (`livetv_play::require_channel`, and the
  same SQL in `livetv_viewer` and `livetv_admin::channel_logo`):
  - **A profile with a grant** to the library sees and plays every
    channel that isn't **hidden**.
  - **An admin** sees and plays every channel. In lists a hidden channel
    is marked "Hidden".
  - **Anyone else** gets a 404, or an empty list on the list routes.
- **Hidden** is how a channel is kept from viewers without removing it.
  A viewer's list, guide and channel up/down never include a hidden
  channel. Opening its id gives a 404, and so does its logo.
- **Export.** A Live TV library (its name, no paths, its grants)
  travels in an export bundle. Its sources, guides, streams and
  programmes don't, because they hold secrets or are re-fetched. Its
  channels are proposed for format v2. See `docs/IMPORT-EXPORT.md` §17.

## 3. Sources: playlists, tuners and the Dispatcharr preset

A **source** is where a library's streams come from. Server → Live TV
lists them (with a library picker when there are several Live TV
libraries). Each row shows:
- the name, the host, and "credentials present" when the address holds
  any;
- the mode ("Every channel" / "Chosen channels");
- "N of M available", "N carried · N channels", and "N copy-protected
  (can't be played)" for a tuner with DRM channels;
- the last refresh, the status and the last error;
- the next refresh, with its cron in UTC;
- Manage, Refresh now and Remove.

The add form asks first **what the source is**: an M3U playlist, an
HDHomeRun tuner, or Dispatcharr.

**Addresses are write-only.** The server keeps a source's address and
never sends it back. Pages show its host (and port), and "credentials
present" when it has a user name, a password or a query string
(`livetv_channels::address_summary`). A token in the path can't be told
apart from a path, so it isn't flagged. The edit form's address box is
blank and only replaces the address. No log, job, notice, Activity entry
or error quotes an address, a stream's URL or a logo's address. Every
failure is a fixed sentence.

### 3.1 An M3U playlist (the primary path, D42 (b))

- **What it needs.**
  - A name, unique among the library's sources.
  - An `http` or `https` address.
  - The selection mode. It has **no default** (LTV1 reading 5), and the
    form's radios start unpicked.
- **Optional.**
  - A User-Agent. Blank uses Parlour's own.
  - The most streams at once, 0 being no limit. This is a provider's
    connection limit (§9).
  - The refresh schedule, a five-field cron in UTC. The default is
    `0 9 * * *`, daily at 09:00 UTC (D43 (a), LTV1 reading 4).
- **What is read** (`parlour_catalog::livetv_m3u`):
  - the `#EXTM3U` header's `url-tvg` / `x-tvg-url`, which are only
    offered as guides (§6);
  - each `#EXTINF` with `tvg-id`, `tvg-name`, `tvg-logo`, `tvg-chno` and
    `group-title`, and the display name;
  - `#EXTGRP`;
  - `#EXTVLCOPT:http-user-agent` / `http-referrer`, kept per stream and
    sent when the stream is opened.

  A stream URL must be absolute `http` or `https`. Other schemes (`udp`,
  `rtmp`, `rtsp`, …) are dropped and counted, never quoted. A file whose
  first line isn't `#EXTM3U` or `#EXTINF` is refused, and so is an HLS
  stream playlist. Neither is ever read as an empty list.
- **A playlist file** can be applied by hand on the source's page ("Or
  apply a playlist file"). It is applied at once, by the same rules as a
  fetch (§7).

### 3.2 An HDHomeRun tuner (optional, LTV8)

- **Added by its address, never discovered.** There is no network
  search and no broadcast (`parlour_catalog::livetv_hdhomerun`). The
  address may be:
  - an IP address or host name, with a port if it needs one
    (`hdhomerun.example.test`, `hdhomerun.example.test:8080`);
  - a full `http`/`https` base, such as an HDHomeRun-emulation link
    (Dispatcharr's HDHR link). A trailing `discover.json` is dropped. A
    query string is refused.

  It is kept as a base URL and shown by host.
- **It is read when it is added.** Parlour fetches `discover.json` at
  once (10 s, 64 KB), so a typo is reported on the form and nothing is
  made. From it Parlour keeps:
  - `DeviceID`, shown as "HDHomeRun 1040ABCD, 2 tuners";
  - `TunerCount`, which becomes the source's **most streams at once**.
    The admin can't set this for a tuner (400). The edit page shows it
    as text, and every refresh reads it again.

  `DeviceAuth` is never read or kept.
- **The lineup.** Each refresh reads `discover.json`, then `LineupURL`
  (else `<base>lineup.json`), with a conditional GET (8 MB, 30 s). A
  lineup entry becomes a stream as follows:
  - the name is `GuideName`, else the number;
  - the number is `GuideNumber`, so a channel is numbered `5.1` when
    that is free;
  - the identity key is `guide-number:<n>`;
  - there is no group, logo or `tvg-id`.

  The lineup's `URL` (`:5004/auto/v<n>`, MPEG-TS) is what the runner
  opens.
- **Tags.** `drm` marks a channel as **copy-protected**. It is listed
  with a "DRM · can't be played" badge and can't be ticked. `all` mode
  doesn't carry it, and playback refuses a channel that has only DRM
  streams (§10). `favorite` shows a "★ favourite" badge. The source's
  page offers "Tick the tuner's favourites", which ticks the playable,
  uncarried ones. Favourites are never ticked on their own.
- **No guide of its own.** A tuner's channels get their guide from an
  XMLTV source the admin adds. Since a tuner gives no `tvg-id`, the
  match is by normalised name (`KHBR-HD` finds `KHBR`, §6).
- **No file upload.** A tuner's lineup comes from the tuner; the upload
  route refuses one (400, §19).

### 3.3 Dispatcharr (a preset, LTV8)

Dispatcharr publishes an M3U, an XMLTV guide and an HDHomeRun emulation
for each channel profile. Parlour is **never a client of Dispatcharr's
API** (`parlour_server::livetv_inputs`). There are two ways to use it:
- **The preset.** "Dispatcharr (its M3U and EPG links)" asks for both
  links, a name (blank means "Dispatcharr"), the selection mode and an
  optional User-Agent. It makes two sources in one transaction, under
  the one name:
  - an M3U playlist source, refreshed at 09:00 UTC;
  - a guide source, refreshed at 09:30 UTC at priority 0.

  Both links are required and must differ. If either list already has
  the name, the preset is refused (409) and nothing is made. Afterwards
  they are ordinary sources, edited and removed one at a time. Nothing
  but Activity's `"preset": "dispatcharr"` remembers that they came from
  the preset.
- **Or its HDHR link as a tuner** (§3.2).

### 3.4 Editing and removing a source

- **Manage** opens `/admin/livetv/sources/{id}`. It has:
  - "Refresh now";
  - the file upload (M3U sources only);
  - the settings: name, new address (write-only), mode, User-Agent,
    most streams at once (text for a tuner) and schedule;
  - the stream list (§4).
- **A new address** clears the source's validators, its last error and
  its failure count, which restarts a stopped schedule. A tuner's new
  address is read at once, as on add.
- **Switching `chosen` → `all`** carries every available, playable
  stream of the source that is on no channel, in playlist order,
  numbered by its free `tvg-chno`. **Switching `all` → `chosen`** keeps
  every channel. New entries arrive unpicked from then on.
- **Remove** deletes the source and its streams, and the channels it
  leaves with no stream. A channel merged across sources keeps its other
  streams.

## 4. Choosing channels

**The two modes** (D42 (c), D43 (c)):
- **`all`** carries every available entry. Each new entry gets a channel
  on the refresh that brings it, and so does any available stream left
  on no channel (a returning one included). In `all` mode **nothing is
  unticked**: an edit that would leave one of its available, playable
  streams on no channel is refused (409). The refusal says to hide the
  channel instead, or switch the source to `chosen`. Ticking in `all`
  mode is a 409 too.
- **`chosen`** carries only what the admin ticks. New entries are listed
  unpicked: "new" means a stream on no channel, and its `created_at`
  says which refresh brought it.

**Ticking** (on the source's page, in `chosen` mode). It can be done:
- by stream: tick the boxes, then "Tick selected (N)";
- by group: "Tick all in group";
- with **ordered include/exclude filters**: a regular expression on the
  group, the name or the URL, with **Preview**, "Tick matches" and
  "Untick matches".

The filter rules (`livetv_channels::Filters`):
- The **first filter that matches** a stream decides it.
- A stream no filter matches is **left out** when the list has an
  include, and **taken** when it has only excludes.
- Patterns ignore case and match anywhere unless anchored. A stream with
  no group is matched as an empty group.
- The limits are 50 filters and 500 bytes a pattern. Rust's `regex` is
  used (no backtracking). An error names the filter by its position,
  never its pattern.
- **Filters are a way of ticking, not a stored rule.** They are applied
  when pressed and not saved, so new entries in `chosen` mode still
  arrive unpicked.

**What a tick does.** Each ticked stream becomes a channel of its own,
with the stream's name and group. It is numbered by the choice under
"Number new channels by":
- the provider's `tvg-chno`, when it is a valid number and free (the
  default);
- the next free whole numbers from N;
- or none.

An unavailable stream isn't ticked, and neither is a DRM one: both are
counted and left. **Unticking** takes a stream off every channel it is
on, and removes the channels left with none.

## 5. Editing channels

Server → Live TV → Edit channels (`/admin/livetv/channels`) lists the
library's channels in **channel order**. Each row shows the cached logo,
the number, name and group, and the streams in failover order (with
their source, and "unavailable" or DRM marks).
- **Channel order.** Numbered channels come first, by number (`5` <
  `5.1` < `5.10` < `6`). The unnumbered follow, by name, ignoring case.
  There is no separate sort column: **the order is the number**.
- **Numbers** are `N` or `N.N`: up to 6 digits, then up to 4. They are
  unique in the library, and blank means unnumbered. The major part
  loses its leading zeros (`007` is `7`). The minor part is kept as
  written (`5.10` and `5.1` differ). A number that is taken is refused
  with its holder's name (409).
- **The inline editor** has number, name, group, Hidden, and the
  failover order (↑/↓, remove a stream).
- **Reorder.** The row's ↑/↓ swaps two neighbours. A reorder deals the
  moved channels' own numbers out again in the new order, so no other
  channel moves. An unnumbered channel in a reorder takes the next free
  whole number after the highest one dealt.
- **The bulk bar**, over a selection:
  - Hide and Show;
  - Set group;
  - "Number from here" (next free from N);
  - "Use provider numbers" (each channel's first stream's `tvg-chno`
    where it is free, else its own number while that is free, else
    unnumbered);
  - Clear numbers;
  - Remove;
  - "Merge into first selected".
- **Merging and failover** (D42 (b), "as in Dispatcharr"). A merge puts
  the other channels' streams after the target's own, in the order
  named, and removes those channels. A channel fails over across at
  most 50 streams, from any of the library's sources. One stream may sit
  on more than one channel.
- **Renames stick.** When a provider renames or regroups an entry, a
  channel follows only while its own name or group still equals the
  old one. An admin's rename or regroup is kept with no "set by hand"
  flag. A changed `tvg-chno` never renumbers a channel on its own.
- **Logos.** A channel's logo is the `tvg-logo` of its first stream, in
  failover order, that names one. The `refresh_livetv` worker fetches it
  into the artwork cache, at `ARTWORK_DIR/livetv/<channel>/logo-<16
  hex>.<ext>`. That happens after every applied refresh, and in a logos
  job, which an upload, a tick, a switch to `all`, a merge, a changed
  first stream and "Fetch logos" each queue. The fetch rules:
  - JPEG, PNG, WebP and GIF are kept, by their bytes, so an SVG is
    refused;
  - POD6's size cap applies;
  - Parlour's own User-Agent is sent;
  - a failed fetch keeps the old copy.

  Pages load Parlour's copy (`/api/v1/livetv/channels/{id}/logo?v=…`),
  never the provider's address.

Channel edits, ticks and links set by hand write **no Activity entry**
(LTV4 reading 13). Adding, changing and removing a source do (§18.2).

## 6. The guide (XMLTV)

Server → Live TV → **Guide (XMLTV)** (`/admin/livetv/guide`) has the
guide sources, the add form, an upload, and "Channels and their guide".

- **A guide source** is an XMLTV address (`.xml` or `.xml.gz`), with:
  - a name;
  - an optional User-Agent;
  - a **priority**, 0–1000, where lower comes first;
  - a schedule, by default `30 9 * * *` (09:30 UTC, so the guide
    follows the playlists).

  Each refresh is capped at 256 MB on the wire, 512 MB unpacked and 5
  minutes all told. A guide file can also be uploaded ("Upload a guide
  file").
- **Suggestions** (D42 (f)). "Suggest from my playlists" reads each M3U
  playlist of the library now. It lists the guide addresses the header
  names, by playlist, host and "credentials present", plus whether one
  is already added. Taking one sends only its key. The server reads the
  playlist again for the address, so the address never passes through
  the page. A suggestion is never added on its own.
- **The window.** A refresh keeps the programmes from 6 hours back up to
  the source's own days ahead, at most 14 days. The 15-minute tick
  deletes programmes that ended before the window.
- **What a refresh replaces.** For each guide channel the file has
  programmes for, the stored ones ending after the first new start are
  replaced. A guide channel the file no longer lists is marked
  unavailable and kept. A failed refresh keeps the old guide.
- **Matching** (`parlour_catalog::livetv_guide`) runs in this order:
  1. a channel's streams' `tvg-id` to the XMLTV channel id, ignoring
     case and outer spaces;
  2. then a **normalised name**: lower case, punctuation as spaces,
     trailing quality words (`hd`, `fhd`, `uhd`, `sd`, `4k`, `1080p`, …)
     dropped, spaces removed. So `BBC One HD`, `bbc one [FHD]` and
     `BBC-One` are one name.

  A `tvg-id` match in any guide beats a name match in a higher one.
  Within each kind, the lower priority number wins. Several channels may
  share a guide channel (an HD and an SD feed).
- **When matching runs:** after every applied guide or playlist refresh
  or upload; after a priority change, a guide removal, a link set back
  to automatic, a tick, a switch to `all`, a channel edit, a failover
  change or a merge; and on **Match again**.
- **By hand.** Each channel row has:
  - **Link…**, a picker over the library's guide channels, searched by
    id or name, up to 100;
  - **No guide**;
  - **Automatic**, which hands the channel back to matching.

  A link by hand is `guide_match = 'manual'`, and matching never
  touches it. Removing a guide source hands every link into it back to
  automatic matching. The row shows how each link was made ("By
  tvg-id", "By name", "By hand") and what is on now. The Show filter
  picks all channels, unmatched only, or set by hand.
- **Icons.** A guide's programme icons are fetched on first sight, when
  a viewer opens a programme (§8). A guide channel's own icon isn't
  used: a channel's logo stays its stream's `tvg-logo`.

## 7. Refresh: schedules, "refresh now", uploads and failures

- **The schedule** (D43 (a)). Each playlist, tuner and guide source has
  its own five-field cron, in UTC. The once-a-minute tick queues **one**
  job when any source is due (its cron has fired since its last
  refresh), unless one is already waiting:
  - `refresh_livetv`, for playlists and tuners;
  - `refresh_livetv_guide`, for guides.

  Each kind has a worker of its own, so a slow guide never holds up a
  playlist. A never-refreshed source is due at the next tick.
- **"Refresh now"** queues a job for that one source, whatever its
  schedule. A second press while it waits returns the same job. It
  counts toward the failures like a scheduled refresh. Server → Jobs
  shows its progress, and any failure listed by the source's name.
- **What a playlist refresh does** (D43; `livetv_refresh`):
  - It is a conditional GET (`If-None-Match` / `If-Modified-Since`) with
    the source's User-Agent and gzip accepted, capped at 64 MB and 60 s.
    A 304 changes nothing and counts as a success.
  - **New entries** get stream rows. In `all` mode each also gets a
    channel.
  - **Gone entries** are marked unavailable and kept, with every pick on
    them. A channel keeps its number, name, guide link and place, and is
    available again when the entry returns. **Nothing is deleted.**
  - **Changed entries** take the playlist's values. A changed URL is
    only stored: whatever is playing keeps running, and the next start
    uses it (D43 (e)).
  - A channel is "unavailable" when none of its streams is. This is
    worked out each time, not stored.
- **The guard.** These change **no stream, channel or pick**:
  - a failed fetch;
  - a file that isn't an M3U;
  - an HLS stream playlist;
  - an empty playlist;
  - for a tuner: a lineup that isn't one, or an empty lineup.

  They stamp the last refresh and the reason, and count one failure. The
  same goes for a guide: a failed fetch, a file that isn't XMLTV, broken
  or cut-off XML, or no channel changes no guide row.
- **Failures in a row.** POD2's numbers (`FEED_FAILING_NOTICE_AT`,
  `MAX_FAILED_CHECKS`) apply:
  - **From 3**, the Dashboard shows a **warning**: "Live TV source
    {source} ({library}) has failed {n} refreshes in a row". For a
    guide: "Live TV guide {source} ({library}) has failed {n} refreshes
    in a row; the old guide is kept".
  - **At 24** it becomes an **error** ("…; its scheduled refresh has
    stopped"), and the source is **no longer due on its schedule**.
    There is no on/off switch: the count is the switch.

  "Refresh now", an upload and a new address still work. A refresh that
  succeeds resets the count, which restarts the schedule and clears the
  notice. The source list shows "Failing (N refreshes in a row)" or
  "Stopped after N failed refreshes in a row", with the last error and
  no next refresh.
- **Uploads** (M3U sources and guides) are applied in the request, not
  queued.
  - A refused file is a 400 that changes nothing. It isn't counted as a
    failure and has no Activity entry.
  - An applied file clears the validators, so the next fetch reads the
    whole list rather than taking a 304 that would keep the upload's
    listing.
  - An upload leaves the refresh state alone, since it says nothing
    about the address.
- **Activity** gets one entry per source per refresh: a 304, a scheduled
  one and a failed one included. A failed entry ends "Nothing was
  changed" for a source, or "The old guide is kept" for a guide (§18.2).

## 8. What a viewer sees

For a profile with a grant (the web, LTV7):
- **The sidebar.** A **Live TV** section with **Channels** and
  **Guide**. With several Live TV libraries, each library gets a pair,
  named by the library. Live TV libraries are left out of Libraries, and
  `/library/{id}` of a Live TV library (its Home tile, say) opens its
  Channels.
- **Channels** (`/livetv`) lists each channel in channel order. A row
  shows:
  - the logo, number and name;
  - what is on now, with its times and how far through it is;
  - what is next;
  - "No guide information" for an unmatched channel.

  There is a group filter when there are groups. A channel opens the
  player, and a programme opens its detail. The list reloads every
  minute.
- **Guide** (`/livetv/guide`) is channels down and time across, with
  sticky channel and time columns, a "Now" flag and line, and a day
  picker. The picker offers Today, Tomorrow, then each later day the
  guide reaches, up to 8. Today runs from half an hour before now to
  midnight and scrolls to now. A later day runs midnight to midnight, in
  the browser's own time.

  A programme's detail shows the title, episode, sub-title, day and
  times, categories, description and icon, with "Watch now" (or "Watch
  {channel}"). The grid itself carries no descriptions or icons, so a
  grid of hundreds of programmes fetches none. It reloads every five
  minutes.
- **The live player** (`/watch/live/{id}`) is a page of its own, not the
  item player. It has:
  - play/pause, CH − / CH +, and a bar over the live window only;
  - the **LIVE** / "−12 s" button, which goes back to live;
  - Info, mute, volume and full screen;
  - the now/next overlay, shown for 6 s when the picture starts.

  On a phone these controls are under the picture, in as many rows as they need.

  The keys are: space; ←/→ for 5 s (10 with Shift) inside the window; L
  to go live; Page Up / Page Down and a remote's channel keys; I for
  Info; M to mute; F for full screen. The browser keeps its own, such as
  Ctrl+F, and Space on a focused button presses that button. Channel
  up/down wraps round at either end, as a TV's does. It replaces the
  history entry, so Back leaves the player.

  There is **no resume, no skip, no autoplay-next, no still-watching
  prompt and no progress**: a live session writes no watch state (§9).
- **When a channel can't play**, the player shows the server's reason
  (the 422 sentence for codecs or DRM, §10), with "Try again" and "Next
  channel: …".
- **When the stream drops**, the player asks for the channel once more
  (at most once a minute). After that it says "The channel stopped
  playing." with "Try again". A server that doesn't answer, as while it is
  being updated, is asked for a minute, so the channel comes back by itself.
  The apps do the same, also for radio (D178, D179).
- **An admin's stop** shows "Playback was stopped by an administrator."
  with "Play again".
- **Hidden channels.** A viewer never sees one. An admin sees them in
  the list, the guide, channel up/down and the player, marked
  "Hidden".

## 9. How a channel plays

D44's proxied remux, built in LTV6 (`parlour_server::live_runner`):
- **One run per watched channel.** The first viewer's playback-info
  starts the run, and every later viewer joins it. Parlour opens the
  upstream itself, reads the status, and pipes the body into one
  `ffmpeg -c copy`. That ffmpeg writes a live HLS of MPEG-TS segments,
  **4 seconds each, 6 in the window**: 24 seconds a viewer can pause or
  rewind into (D42 (e): no timeshift storage). An HLS upstream is
  handed to ffmpeg by address, since ffmpeg must fetch its segments.
- **Failover.** The channel's streams are tried in its failover order.
  These are skipped: unavailable streams, DRM streams, non-`http(s)`
  URLs, and streams whose source is at its limit. Each stream gets 10 s
  to answer and 20 s to a first segment. playback-info waits up to 45 s
  in all, so the URL it gives plays at once.
- **Limits.** A source's **most streams at once** (0 = none; a tuner's
  is its tuner count) caps the runs using it. A stream counts as busy
  when:
  - its source is full (the stream isn't asked);
  - it answers 503;
  - it answers with `X-HDHomeRun-Error: 805`, on any status.

  A busy stream is skipped, and asked again for 3 seconds when no other
  one starts: who changes channel leaves the old one at about the same
  moment. When nothing started and anything was busy, the viewer is told
  **all tuners / connections are in use**. The count is kept in the
  server's memory: one connection per running channel.
- **Leaving** (D174). A viewer has left a channel when the player reports
  `stopped`, when an admin stops the session, when the channel is refused,
  or when the profile asks for another channel before this one has a
  session. The run ends about 10 s after its last viewer left. It ends at
  once when a channel of the same source is opened, which then waits until
  this one's connection is closed, whether or not the source has a limit.
  Another device of the profile keeps the channel by its own session.
- **Requests** send the stream's own `#EXTVLCOPT` User-Agent, else its
  source's, else Parlour's, and the stream's Referer. Up to 5 redirects
  are followed.
- **Idle and stalls.** A run whose HLS nobody has asked for in **60 s**
  is stopped, and its upstream closed. A run also ends when its upstream
  ends, or **stalls**, with no new segment for 30 s. The player then
  asks playback-info again, which starts a new run, so a changed URL
  applies (D43 (e)). There is no automatic reconnect inside a run.
- **Scratch.** Each run writes to `<cache>/live/<channel>/<run>`. The
  folder is emptied before each attempt and removed when the run ends.
  `<cache>/live` is cleared when the server starts. It is separate from
  the VOD remux cache.
- **Codecs.** The web player gets **H.264** video with **AAC or MP3**
  sound. Live segments go through hls.js on every browser, so this is
  narrower than the VOD web profile. MPEG-2, HEVC, AC-3 and the rest are
  **converted** (below). A native client name (`?client=`) gets
  its own sets: `ios` and `tvos` take H.264 with AAC, MP3, AC-3 or E-AC-3,
  because Apple's player has no MPEG-2 and takes HEVC only in fMP4, not in
  these MPEG-TS segments (D126). Android's take more. The codecs
  are read from ffmpeg's report of its input.
- **Conversion** (D151, `live_convert`). A second ffmpeg reads the run's
  own window from disk and writes H.264 and AAC to `converted/` in the
  run's folder. It opens no connection, and everyone who needs it shares it.
  - Video that is H.264, and sound that is AAC or MP3, is copied.
  - The preferred encoder makes the picture: a card up to 1080p at 8 Mb/s,
    the processor up to 720p at 4.5 Mb/s. Interlaced pictures are
    deinterlaced and HDR is mapped to SDR. If a card fails before the first
    segment, the processor tries once, and the card has failed only if that
    works (D78).
  - It takes room from the same encoder budget as films. Downloads being
    converted give way to it.
  - It ends with its run, or when nobody has asked for it for the idle
    grace, while the channel plays on for others. If its ffmpeg dies, its
    stream is a 404, and asking playback-info again makes it anew.
  - It takes some seconds more to start than a copied channel.
- **Sessions.** A live session is in **Now Playing** (Server →
  Sessions), shown as "Watching · live TV" with the channel's number,
  name and logo. A radio station's session says "Listening · radio"
  instead (the session list carries the library's kind; LTV10
  discrepancy 2, fixed in the review/fix loop). It is in **Activity** (`playback.start`,
  `playback.stop`). The **admin stop** works on it: it revokes that
  profile's channel tokens, and the channel plays on for anyone else.
  **No `user_data` is written**: there is no position, play count or
  Continue Watching.
- **The logged ffmpeg command** shows `<address>` and `<referrer>` in
  place of the real ones. ffmpeg's own output is read for the codecs
  and never logged.

## 10. What can go wrong, and what the admin sees

| What happened | What the viewer sees | What the admin sees |
|---|---|---|
| Every stream busy: a source at its limit, a 503, or HDHomeRun error 805 | "All tuners / connections for this channel are in use. Try again when someone stops watching." (503 `all_tuners_in_use`) | Now Playing shows who holds the channels. For a tuner, the limit is the tuner count on the source list |
| A channel with only DRM streams (a tuner's `drm` tag) | "This channel is copy-protected (DRM) on its tuner, and Parlour can't play copy-protected channels." (422 `unplayable`), before any tuner is asked | The tuner's page badges the stream "DRM · can't be played"; the list counts copy-protected streams; the channels page marks a channel left with only DRM ones |
| Codecs the client can't decode | The channel, converted by the server | Now Playing shows Transcode |
| The same, with no encoder that works | "This channel's video is MPEG-2, which the web player can't decode. This server can't convert video now." (422 `unplayable`; the codec is named) | No entry: the refusal is the viewer's alone |
| The same, with the encoder full | "… The server is converting as many videos as it can. Try again when one of them ends." (503 `unavailable`) | Now Playing shows what is being converted |
| No stream answered | "None of this channel's streams could be started. Its provider may be down." (502) | The source's status, if its refreshes fail too |
| A channel with no available stream | "This channel has no stream to play." (409) | The channel shows as unavailable; its streams show "unavailable" |
| Still starting after 45 s | "The channel is still starting. Try again in a moment." (503 `unavailable`) | — |
| The stream stalled or ended mid-view | The player asks once more, then "The channel stopped playing." with "Try again" | — |
| An admin stopped the session | "Playback was stopped by an administrator." with "Play again" | `playback.stopped_by_admin` in Activity |
| A playlist, tuner or guide keeps failing | Nothing changes for viewers: no channel is removed, and the old guide is kept | A Dashboard warning from 3 failures in a row, an error at 24 (schedule stopped); the source's status and last error; `livetv.failed` / `livetv.guide_failed` in Activity; the job's errors by source name |
| A logo can't be cached | The old logo, or none | The job lists "the logo wasn't cached: …" by the channel's name |

Every one of these is a fixed sentence. None quotes an address, a token
or anything the provider sent.

---

# Part 2 — the API contract

## 11. Conventions

- **Paths** are under `/api/v1` on the server's address (port 8585 by
  default). Requests send JSON with `Content-Type: application/json`.
  Answers are JSON unless a route says otherwise (images, HLS, the HLS's
  503).
- **Values.** Ids are UUIDs. Times are RFC 3339, answered in UTC.
  Channel numbers are strings (`"5"`, `"5.1"`, `"5.10"`), or `null` when
  a channel is unnumbered.
- **Errors** are `{"error": {"code": "…", "message": "…"}}`. The codes
  are: `bad_request` 400, `unauthorized` 401, `not_found` 404,
  `conflict` 409, `unplayable` 422, `upstream_error` 502,
  `all_tuners_in_use` 503, `unavailable` 503, `database_error` /
  `internal_error` 500. **The framework's own rejections are JSON too**
  since the review/fix loop (2026-12-02, CL6 reading 2): a body that
  isn't JSON (400 `bad_request`), a missing or mistyped field (422
  `unprocessable`), and no JSON content type (415
  `unsupported_media_type`), with the framework's sentence as the
  message. So is an **unknown field**, since every Live TV request body
  is `deny_unknown_fields` (422 `unprocessable`). An over-sized upload
  is answered by the body limit (413 `payload_too_large`). Branch on
  the status and code, as `docs/API-AUDIO.md` §1 says.
- **Auth.**
  - **Admin routes** (`/api/v1/admin/livetv/…`) take an admin's web
    session. Anyone else, signed in, gets the admin surface's **404**
    `"no such route"`, never a 403. A request with no session gets 401
    `"not signed in"`.
  - **Viewer and playback routes** (`/api/v1/livetv/…`) take a **web
    session with a profile selected**. With no profile selected they
    answer 400 `"select a profile first"`, except the logo route,
    which answers 404 `no such channel` to anyone but an admin. The
    access rule is §2's.
  - **The HLS route** also takes the channel-scoped **stream token** in
    `?token=` (§17.2).
  - **Device tokens** (CL1) reach the viewer and playback-info routes
    and radio's, with the token's profile (D126). A token is never an
    admin, so it never sees a hidden channel. Admin routes answer it 401.
- **Secrets.** No answer carries a source's address, a guide's address,
  a stream's URL, a logo's or an icon's address. Sources answer `host`
  and `credentials`. Streams answer `has_logo`, guide channels
  `has_icon`, and logos and icons are served by Parlour.
- **In the examples:** `…` marks values left out, ids like `5d0c…` are
  shortened UUIDs, and hosts are `.example.test`.

## 12. Admin: sources

Module `parlour_server::livetv_admin` (LTV4, LTV8). Refresh and upload
are in `parlour_server::livetv` (LTV3).

### 12.1 The source object

```json
{
  "id": "5d0c…", "library_id": "a1b2…", "kind": "m3u",
  "name": "Harbour IPTV",
  "host": "iptv.example.test", "credentials": true,
  "user_agent": null, "max_streams": 0,
  "selection_mode": "chosen", "refresh_schedule": "0 9 * * *",
  "last_checked_at": "2026-12-02T09:00:04.1Z", "last_error": null,
  "consecutive_failures": 0, "schedule_stopped": false,
  "next_refresh_at": "2026-12-03T09:00:00Z",
  "device_id": null,
  "streams": 412, "available_streams": 409, "drm_streams": 0,
  "carried_streams": 37, "channels": 36,
  "created_at": "2026-12-01T18:22:51.6Z"
}
```

- `kind`: `m3u` or `hdhomerun`.
- `host`: the address's host (and port), or `null` when it doesn't
  read. `credentials`: whether it has a user name, a password or a query
  string.
- `max_streams`: 0 is no limit. For a tuner it is `TunerCount`.
- `schedule_stopped`: 24 failures in a row or more. `next_refresh_at`
  is then `null`. It is "now" for a source never refreshed.
- `device_id`: a tuner's `DeviceID`, `null` for a playlist.
- `drm_streams`: available streams tagged `drm`.

### 12.2 Routes

**`GET /api/v1/admin/livetv/libraries/{id}/sources`** returns
`[source, …]` by name.
- 404 `no such library`.
- 400 `Only a Live TV or radio library has channels.` for another kind
  (LTV10: a radio library's sources are listed and added here too;
  Part 3).

**`POST /api/v1/admin/livetv/libraries/{id}/sources`** adds a source.

```json
{"name": "Harbour IPTV", "kind": "m3u",
 "address": "https://iptv.example.test/get.php?…",
 "selection_mode": "chosen",
 "user_agent": null, "max_streams": 0, "refresh_schedule": "0 9 * * *"}
```

- **Fields.**
  - `kind` defaults to `m3u`.
  - `selection_mode` (`all` | `chosen`) is required.
  - `refresh_schedule` defaults to `0 9 * * *`.
  - For `"kind": "hdhomerun"`, `address` is an IP address or host name,
    or an http(s) base. Its `discover.json` is read before anything is
    stored. `max_streams` must not be sent.
- **201** returns the source object plus `"refresh_job_id"`: the first
  refresh, queued at once.
- **Refusals** (§19): kind, name, address, tuner address, User-Agent,
  a tuner's limit, a negative limit, mode, schedule; 409 for a name
  already taken; 400 `That tuner can't be added: {reason}.`.

**`GET /api/v1/admin/livetv/sources/{id}`** returns
`{"source": {…}, "streams": [stream, …], "groups": [group, …]}`.
- A stream:

  ```json
  {"id": "…", "name": "Harbour News HD", "group": "News",
   "tvg_id": "harbour.news", "tvg_chno": "101", "has_logo": true,
   "available": true, "drm": false, "favorite": false, "position": 0,
   "created_at": "…", "last_seen_at": "…", "channel_ids": ["…"]}
  ```

  It is in playlist order. `channel_ids` is empty when the stream isn't
  carried ("new" in `chosen` mode). No stream URL is sent.
- A group is `{"group": "News" | null, "streams": 12, "carried": 3}`.
- 404 `no such source`.

**`PUT /api/v1/admin/livetv/sources/{id}`** changes any of `name`,
`address`, `user_agent` (`null` clears it), `max_streams`,
`selection_mode` and `refresh_schedule`, but never the kind.
- **200** returns the source object plus `"channels_added"`: the
  channels made by a switch to `all`.
- A new address clears the validators, the last error and the failure
  count. A tuner's new address is read at once.
- For a tuner, `max_streams` equal to the current count is let through,
  and any other value is a 400.

**`DELETE /api/v1/admin/livetv/sources/{id}`** returns 200
`{"streams_removed": n, "channels_removed": n}`. Channels keeping a
stream from another source stay.

**`POST /api/v1/admin/livetv/sources/{id}/refresh`** ("refresh now")
answers **202** with the job (§18.1).
- A second call while it waits returns the same job.
- 404 `no such source`.
- 400 `This kind of source isn't refreshed.` exists for a kind other
  than `m3u` / `hdhomerun`. No such kind exists today.

**`POST /api/v1/admin/livetv/sources/{id}/playlist`** takes the playlist
file as the raw body, plain or gzip, up to 64 MB. It is applied now.
- **200** returns the apply report:

  ```json
  {"entries": 412, "new": 3, "changed": 1, "gone": 2, "returned": 0,
   "channels_added": 0, "channels_updated": 1,
   "skipped": {…}}
  ```

  `skipped` counts dropped entries by reason, never quoting them.
- 400 `That file can't be used: {reason}.` changes nothing (§19).
- A tuner is refused here (§19; see the LTV9 discrepancy in TODO.md).
- An applied file queues a logos job.

## 13. Admin: selection and channels

### 13.1 Ticking

**`POST /api/v1/admin/livetv/sources/{id}/selection`**

```json
{"action": "tick",
 "stream_ids": ["…"], "groups": ["News", null],
 "filters": [{"action": "include", "field": "group", "pattern": "^News"},
             {"action": "exclude", "field": "name", "pattern": "\\bSD$"}],
 "numbering": {"mode": "next_free", "from": 100}}
```

- **Fields.**
  - `action`: `tick` | `untick` | `preview`.
  - At least one of `stream_ids`, `groups` or `filters` is needed. What
    they name is joined.
  - A `null` group is the streams with no group.
  - A filter's `field` is `group` | `name` | `url`.
  - `numbering`, for a tick: `{"mode": "provider"}` (the default),
    `{"mode": "next_free", "from": N}` or `{"mode": "none"}`.
- **200** returns:

  ```json
  {"matched": ["…"], "ticked": 2, "unticked": 0, "channels_added": 2,
   "channels_removed": 0, "unchanged": 1, "unavailable": 0, "drm": 0}
  ```

  `matched` is in playlist order. `preview` changes nothing. A tick
  leaves unavailable and DRM streams, and counts them. An untick removes
  the channels it leaves empty.
- **Refusals:**
  - 409 for a `tick` on an `all` source.
  - 409 for an `untick` on an `all` source **only when it would leave
    an available, playable stream on no channel**: LTV4 reading 2's
    rule, with that rule's sentence (§19). An untick of streams an
    `all` source can spare, such as unavailable or DRM ones, goes
    through. *Before the review/fix loop (2026-12-02) every untick on
    an `all` source was refused with the tick sentence; LTV9
    discrepancy 2, fixed.*
  - 400 for no names, bad filters, or stream ids that aren't this
    source's.

### 13.2 Channels

**The channel object** (admin):

```json
{"id": "…", "number": "101", "name": "Harbour News", "group": "News",
 "hidden": false, "available": true,
 "logo_url": "/api/v1/livetv/channels/…/logo?v=<16 hex digits>",
 "provider_number": "101",
 "guide_channel_id": "…", "guide_match": "tvg_id",
 "streams": [{"stream_id": "…", "source_id": "…", "source": "Harbour IPTV",
              "name": "Harbour News HD", "group": "News", "tvg_chno": "101",
              "available": true, "drm": false}]}
```

- `available` is true when any stream is available **and playable**:
  a stream marked `drm` doesn't count, since playback refuses it (422).
  *Fixed in the review/fix loop, 2026-12-02 (LTV9 discrepancy 4);
  before, a channel with only DRM streams read `true`.*
- `provider_number` is the first stream's `tvg-chno`.
- `guide_match` is `tvg_id` | `name` | `manual`, or `null` when the
  channel is automatic and unmatched.
- `streams` is in failover order.
- `logo_url` is `null` when nothing is cached.

**The routes:**
- **`GET /api/v1/admin/livetv/libraries/{id}/channels`** returns
  `[channel, …]` in channel order (§5).
- **`PATCH /api/v1/admin/livetv/channels/{id}`**
  `{"name"?, "group"?, "number"?, "hidden"?}`. A `null` group or number
  clears it. It answers 200 with the channel.
  - 409 `Number {n} is already {holder}'s.`
  - 400 for a malformed number, an empty or too-long name, or a
    too-long group.
- **`PUT /api/v1/admin/livetv/channels/{id}/streams`**
  `{"stream_ids": [...]}` sets the failover order, from any of the
  library's sources, 1–50 ids with no repeats. It answers 200 with the
  channel. 409 when it would leave an `all` source's stream uncarried.
- **`POST /api/v1/admin/livetv/channels/{id}/merge`**
  `{"channel_ids": [...]}` moves those channels' streams after this
  one's own and removes the channels. It answers 200 with the channel.
  400 for merging into itself or more than 50 streams.
- **`POST /api/v1/admin/livetv/libraries/{id}/channels/bulk`**
  `{"channel_ids": [...], "action": …, "group"?, "from"?}`, with up to
  10,000 ids.
  - `action` is `hide` | `show` | `group` | `number_from` |
    `provider_numbers` | `clear_numbers` | `remove`.
  - `group` needs `"group"` (`null` for none). `number_from` needs
    `"from"`.
  - It answers 200 `{"channels": n, "changed": n, "unnumbered": n}`.
  - `remove` gets the 409 under `all` mode's rule.
- **`POST /api/v1/admin/livetv/libraries/{id}/channels/order`**
  `{"channel_ids": [...]}` deals the channels' numbers out again in this
  order. It answers 200 with the library's whole channel list.
- **`POST /api/v1/admin/livetv/libraries/{id}/logos`** queues a logos
  job and answers **202** with it. A waiting one is returned instead.
- **`GET /api/v1/livetv/channels/{id}/logo`** returns the cached logo
  bytes.
  - It needs a web session and §2's access (a profile isn't required
    for an admin).
  - The headers are `Cache-Control: private, max-age=604800` and
    `X-Content-Type-Options: nosniff`.
  - 404 `no such channel` or `no logo cached for that channel`.

## 14. Admin: the guide

Module `parlour_server::livetv_guide` (LTV5). On these routes a library
of another kind is 400 `Only a Live TV library has a guide.`.

**The guide source object:**

```json
{"id": "…", "library_id": "…", "name": "Harbour Guide",
 "host": "epg.example.test", "credentials": false, "user_agent": null,
 "priority": 0, "refresh_schedule": "30 9 * * *",
 "last_checked_at": "…", "last_error": null, "consecutive_failures": 0,
 "schedule_stopped": false, "next_refresh_at": "…",
 "channels": 250, "available_channels": 248,
 "programmes": 18430, "guide_until": "2026-12-09T06:00:00Z",
 "linked_channels": 34, "created_at": "…"}
```

**The routes:**
- **`GET /api/v1/admin/livetv/libraries/{id}/guide-sources`** returns
  them by priority, then name.
- **`POST /api/v1/admin/livetv/libraries/{id}/guide-sources`**
  `{"name", "address" | "suggestion": {"source_id", "key"},
  "user_agent"?, "priority"?, "refresh_schedule"?}`. Exactly one of
  `address` and `suggestion` is given. The priority defaults to 0 and
  the schedule to `30 9 * * *`. **201** returns the object plus
  `"refresh_job_id"`.
- **`GET /api/v1/admin/livetv/libraries/{id}/guide-suggestions`**
  returns:

  ```json
  {"suggestions": [{"source_id": "…", "source": "Harbour IPTV",
                    "key": "<16 hex digits>", "host": "epg.example.test",
                    "credentials": true, "added": false}],
   "errors": [{"source_id": "…", "source": "Other IPTV", "error": "…"}]}
  ```

  `errors` lists each playlist that couldn't be read, by name, with a
  fixed sentence.
- **`GET` / `PUT` / `DELETE /api/v1/admin/livetv/guide-sources/{id}`**:
  - `PUT` takes `{"name"?, "address"?, "user_agent"? (null clears),
    "priority"?, "refresh_schedule"?}`. It answers the object plus
    `"matching"`, a match report when the priority changed (else
    `null`). A new address clears the validators, the last error and
    the count.
  - `DELETE` answers `{"channels_removed", "programmes_removed",
    "matching"}`. Every link into the guide goes back to automatic.
- **`POST /api/v1/admin/livetv/guide-sources/{id}/refresh`** answers
  **202** with the job.
- **`POST /api/v1/admin/livetv/guide-sources/{id}/guide`** takes the
  XMLTV file as the raw body, plain or gzip, up to 256 MB. It answers
  **200** with the guide report:

  ```json
  {"channels": 250, "new_channels": 0, "gone_channels": 2,
   "returned_channels": 0, "programmes": 18430,
   "programmes_replaced": 17990, "programmes_listed": 21000,
   "skipped": {…}, "matching": {…}}
  ```

  400 `That file can't be used: {reason}.` changes nothing.
- **`GET /api/v1/admin/livetv/libraries/{id}/guide`** returns
  `{"sources": [...], "counts": match_report, "channels": [...]}`. Each
  channel is:

  ```json
  {"id": "…", "number": "101", "name": "Harbour News", "group": "News",
   "hidden": false, "tvg_ids": ["harbour.news"], "guide_match": "tvg_id",
   "guide": {"guide_channel_id": "…", "xmltv_id": "harbour.news",
             "display_name": "Harbour News", "guide_source_id": "…",
             "source": "Harbour Guide", "priority": 0, "available": true},
   "now": {"title": "Morning Bulletin", "starts_at": "…", "ends_at": "…"}}
  ```

- **A match report** is `{"channels", "by_tvg_id", "by_name", "manual",
  "unmatched", "changed"}`.
- **`GET /api/v1/admin/livetv/libraries/{id}/guide-channels?q=`**
  returns up to 100 of `{"id", "xmltv_id", "display_names",
  "guide_source_id", "source", "priority", "available", "has_icon",
  "programmes"}`. The search is by id or display name, `q` up to 200
  characters.
- **`PUT /api/v1/admin/livetv/channels/{id}/guide`** takes one of:
  - `{"link": "manual", "guide_channel_id": "…"}`;
  - `{"link": "none"}`;
  - `{"link": "auto"}`, which matches the library again.

  It answers 200 `{"channel_id", "guide_channel_id", "guide_match"}`.
- **`POST /api/v1/admin/livetv/libraries/{id}/guide/match`** ("Match
  again") answers 200 with a match report.

## 15. Admin: the Dispatcharr preset

**`POST /api/v1/admin/livetv/libraries/{id}/dispatcharr`**
(`parlour_server::livetv_inputs`)

```json
{"name": "Dispatcharr",
 "m3u_address": "https://dispatcharr.example.test/output/m3u/…",
 "epg_address": "https://dispatcharr.example.test/output/epg/…",
 "selection_mode": "all", "user_agent": null}
```

- `name` defaults to "Dispatcharr" and is used for both sources.
- **201** returns `{"source": source, "guide_source": guide_source,
  "refresh_job_id", "guide_refresh_job_id"}`.
- **Refusals:** a missing or non-http(s) link, the two links the same,
  no mode (400); the name taken in either list (409). Nothing is made in
  either case.

## 16. Viewer routes

Module `parlour_server::livetv_viewer` (LTV7). These routes take a web
session with a profile selected, or a device token, and follow §2's
access rule. **A list
holds exactly the channels its caller could open one at a time**, so
channel up/down never lands on a 404. A profile with no grant gets an
empty list, not a 404.

**The channel object** (viewer):

```json
{"id": "…", "library_id": "…", "number": "101", "name": "Harbour News",
 "group": "News", "logo_url": "/api/v1/livetv/channels/…/logo?v=…",
 "hidden": false, "has_guide": true,
 "now":  {"id": "…", "title": "Morning Bulletin", "subtitle": null,
          "episode": null, "categories": ["News"],
          "starts_at": "2026-12-02T14:00:00Z", "ends_at": "2026-12-02T15:00:00Z",
          "icon_url": "/api/v1/livetv/programmes/…/icon"},
 "next": {…}}
```

- "Now" is the first programme airing. "Next" is the first to start
  after now. In a gap only `next` is set.
- `icon_url` is Parlour's route when the guide names an icon, never the
  icon's own address.
- `hidden` is only ever true for an admin.

**The routes:**
- **`GET /api/v1/livetv/channels?library=`** returns `[channel, …]` in
  channel order, across every Live TV library or only `library`. A
  malformed `library` is 404 `no such library`. One that isn't a Live TV
  library gives an empty list.
- **`GET /api/v1/livetv/channels/{id}`** returns the channel plus
  `"up"` and `"down"`. Each is `{"id", "number", "name"}`, the next and
  previous channel in its library's order, wrapping round. Both are
  `null` when it is the only channel. 404 `no such channel`.
- **`GET /api/v1/livetv/guide?library=&from=&to=`** returns:

  ```json
  {"from": "…", "to": "…", "now": "…",
   "first_start": "…", "last_end": "…",
   "channels": [{…channel…, "programmes": [programme, …]}]}
  ```

  - With neither bound, the stretch is the half hour now is in, plus 3
    hours. `from` alone means `from` plus 3 hours.
  - `to` must come after `from`, and the stretch is at most 36 hours.
  - The programmes are those overlapping the stretch, in start order.
  - `first_start` / `last_end` cover everything the guide holds for
    these channels, for the day picker. They are `null` with no
    programmes.
  - 400 for a bad time or a bad stretch (§19).
- **`GET /api/v1/livetv/programmes/{id}`** returns `{"id", "title",
  "subtitle", "description", "episode", "categories", "starts_at",
  "ends_at", "icon_url"}`. It is open to whoever may see a channel
  linked to its guide channel. Otherwise it is 404 `no such programme`.
- **`GET /api/v1/livetv/programmes/{id}/icon`** returns the icon bytes
  from the cache.
  - On first sight Parlour fetches the icon into
    `ARTWORK_DIR/livetv/icons/<16 hex>.<ext>`: http(s) only,
    JPEG/PNG/WebP/GIF by their bytes, POD6's cap.
  - A failure is remembered for 6 hours (a `.miss` marker).
  - An hourly prune removes copies no programme names, old markers and
    stale partial files.
  - The header is `Cache-Control: private, max-age=86400`.
  - 404 `no icon for that programme` covers none named, a dead host,
    and a page that isn't an image.

## 17. Playback: playback-info, the HLS and the sessions

Modules `parlour_server::livetv_play` and `live_runner` (LTV6), plus
`parlour_server::playback` for the sessions.

### 17.1 `GET /api/v1/livetv/channels/{id}/playback-info?client=&convert=`

This starts the channel, or joins its run, and waits for its first
playlist (up to 45 s).
- `client`: `web` (the default, and the answer for any unknown name),
  `android`, `androidtv` / `firetv`, `ios` or `tvos`. It picks the codec
  sets (§9).
- `convert=true`: the device found that it can't decode the channel as it
  is, so give it converted (D151). The server also converts without being
  asked when the client's codec set lacks the channel's.
- There is no `network` parameter any more (one sent is ignored): the
  server works out `lan`, `tailnet` or `public` from the client's
  address (T19, D59) and records it in the session's plan.

**200:**

```json
{"channel_id": "…", "name": "Harbour News", "number": "101",
 "logo_url": "/api/v1/livetv/channels/…/logo?v=…",
 "stream_kind": "hls",
 "stream_url": "/api/v1/livetv/channels/…/hls/playlist.m3u8?token=…",
 "live": true, "converted": false, "window_secs": 24,
 "video": {"codec": "h264", "width": 1280, "height": 720},
 "audio": {"codec": "aac", "channels": 2}}
```

- `stream_kind` is always `"hls"` (D44: no direct path).
- `converted`: made for this player. `stream_url` is then under
  `/converted/` instead of `/hls/`.
- `video` / `audio` are what ffmpeg read from the input, or what the
  conversion makes, or `null`.

**Not a stream** (in the order they are checked; with no session at
all, 401 `not signed in` comes first):

| Status | Code | Message |
|---|---|---|
| 400 | `bad_request` | `select a profile first` |
| 404 | `not_found` | `no such channel` (no access, hidden, or none — or a malformed id, as on every other Live TV route; before the review/fix loop it was the framework's plain-text 400, LTV9 discrepancy 3) |
| 422 | `unplayable` | `This channel is copy-protected (DRM) on its tuner, and Parlour can't play copy-protected channels.` |
| 503 | `unavailable` | `The channel is still starting. Try again in a moment.` |
| 503 | `all_tuners_in_use` | `All tuners / connections for this channel are in use. Try again when someone stops watching.` |
| 409 | `conflict` | `This channel has no stream to play.` |
| 502 | `upstream_error` | `None of this channel's streams could be started. Its provider may be down.` |
| 502 | `upstream_error` | `The channel's stream stopped as it started. Try again.` |
| 422 | `unplayable` | `{why} This server can't convert video now.` / `… can't convert HDR video.` / `{why} There is nothing simpler to convert it to.` |
| 503 | `unavailable` | `{why} The server is converting as many videos as it can. Try again when one of them ends.` |
| 502 | `upstream_error` | `{why} The server couldn't convert it.` |

`{why}` is `This channel's {what}, which {player} can't decode.`, or `This
device can't decode this channel.` after `convert=true`:
- `{what}` is `video is {codec}`, `sound is {codec}`, or `video is
  {codec} and its sound is {codec}`. Codecs are named in words: `H.264`,
  `HEVC (H.265)`, `MPEG-2`, `AC-3 (Dolby Digital)`, `E-AC-3 (Dolby
  Digital Plus)`, `MPEG audio layer II`, …
- `{player}` is `the web player`, or `this app` for a native client
  name.

### 17.2 The stream token and the HLS

- **The token** is the same 6-hour HMAC as a file's stream token, with
  the channel in place of the file and a `scope: "channel"` claim. A
  file's token has no scope. So **neither kind opens the other's
  routes**, and every token minted before LTV6 still works.
- **`GET /api/v1/livetv/channels/{id}/hls/playlist.m3u8?token=`** returns
  the live playlist, `application/vnd.apple.mpegurl`. **Every segment
  line carries the token**, so a player with no session cookie works
  segment by segment, and so does an admin's stop.
- **`GET /api/v1/livetv/channels/{id}/hls/seg-N.ts?token=`** returns a
  segment, `video/mp2t`.
- Both answer `Cache-Control: no-cache, no-store`. Each request resets
  the run's idle clock.
- **Auth.** A valid channel token, or else a web session whose profile
  passes §2's rule.

**Not a stream:**

| Status | Body | When |
|---|---|---|
| 401 | `unauthorized`, `this stream was stopped` | the token was revoked by an admin's stop |
| 401 | `unauthorized`, `media access denied` | no valid token and no session with access |
| 404 | `not_found`, `not found` | not `playlist.m3u8` or `seg-<digits>.ts`, a segment already gone, or a conversion that ended: ask playback-info again |
| 503 | plain text `the channel is starting`, `Retry-After: 1` | the run is still starting |
| 404 | `not_found`, `This channel isn't playing now. Open it again.` | the run has stopped (idle, stalled, ended): ask playback-info again |

### 17.3 Sessions: the playback reports

The video reports, with `channel_id` in place of `item_id` (as POD5's
take `episode_id`):
- **`POST /api/v1/playback/start`** with `{"channel_id": "…",
  "client_name"?, "client_version"?, "device_name"?}` answers 200
  `{"session_id": "…"}`. It adds the session to Now Playing and writes
  `playback.start` to Activity.
- **`POST /api/v1/playback/progress`** with `{"channel_id": "…",
  "session_id"?}` answers 204. It keeps the session live, and the
  position is ignored.
  - The web player sends one every 10 s. A session counts as live for
    90 s after its last report.
  - After an admin's stop it answers 409 `this playback session was
    stopped by an administrator`.
- **`POST /api/v1/playback/stopped`** with `{"channel_id": "…",
  "session_id"?}` answers 204. It ends the session and writes
  `playback.stop`. **Send it on leaving a channel**: it frees the tuner
  (§9, D174).
- Sending `channel_id` with a different `item_id`, or with
  `episode_id`, is 400 `send one of item_id, episode_id or channel_id`.
  A channel the profile can't see is 404 `no such channel`.
- **No `user_data` row is written** for a live session.

### 17.4 Now Playing and the admin stop

- **`GET /api/v1/admin/sessions`** lists a live session with:
  - `"item_kind": "livetv_channel"`, `item_id` and `channel_id` (the
    channel's id), `channel_number` and `item_title` (its name);
  - `library_kind`: `"livetv"`, or `"radio"` for a station, so Now
    Playing says "Watching · live TV" or "Listening · radio" (review/fix
    loop, LTV10 discrepancy 2). It is `null` on every other session;
  - `artwork_url` (its cached logo);
  - `position_ms: 0`;
  - `plan`: `{"action": "Remux", "reason": "Live", "delivery": "live",
    …}`, with `video.mode` / `audio.mode` `"copy"`.
- **`POST /api/v1/admin/sessions/{id}/stop`** revokes the profile's
  tokens for the channel and writes `playback.stopped_by_admin`
  ("{admin} stopped {viewer}'s playback of {number} {name}"). Its detail
  holds `session_id` and `channel_id`. The run goes on for other
  viewers.

## 18. Jobs, Activity and notices

### 18.1 Jobs

Both kinds are on the Postgres queue, each with a worker of its own. A
"refresh now" or logos route answers with the job:
`{"id", "kind", "library_id", "payload", "status", "progress_done",
"progress_total", "errors", "result", "created_at", "started_at",
"finished_at"}`.

| Kind | Payload | What it does | `result` |
|---|---|---|---|
| `refresh_livetv` | `{"trigger": "schedule"}` | every playlist and tuner due now | `{"sources", "applied", "not_modified", "failed", "new_streams", "changed_streams", "gone_streams", "returned_streams", "channels_added", "logos_cached", "logos_failed"}` |
| `refresh_livetv` | `{"source_id": "…"}` | that source, whatever its schedule ("refresh now", and on add) | as above |
| `refresh_livetv` | `{"logos": "<library id>"}` | that library's logos only | as above |
| `refresh_livetv_guide` | `{"trigger": "schedule"}` / `{"guide_source_id": "…"}` | guides due now / that guide | `{"sources", "applied", "not_modified", "failed", "channels", "programmes"}` |

- **The tick** queues a scheduled job only when none of its kind is
  waiting, and none started within the hour is still running.
- **Errors.** A source's failure doesn't fail the job. It is listed in
  `errors` by the source's (or channel's) name:
  - `the playlist wasn't refreshed: {reason}`;
  - `the lineup wasn't refreshed: {reason}` for a tuner;
  - `the guide wasn't refreshed: {reason}`;
  - `the logo wasn't cached: {reason}`.

  Only a database error, or a payload naming no valid id, fails the job:
  `the job names no valid source` / `library` / `guide`. The Dashboard's
  failed-job notice reads "Live TV refresh failed" or "Live TV guide
  refresh failed".

The **reasons** a refresh records (in `last_error`, the job and
Activity) are fixed sentences:
- **Playlist:**
  - `could not fetch the playlist: {it took too long | could not
    connect | too many redirects | the answer was cut off | the request
    failed}`;
  - `the playlist's address answered HTTP {n}`;
  - `the playlist is larger than 64 MB`;
  - `the playlist's gzip data can't be read`;
  - `the playlist came in an encoding Parlour doesn't read`;
  - `the source's address isn't an http or https address`;
  - `the source's User-Agent can't be sent as a header`;
  - `not an M3U playlist (it doesn't start with #EXTM3U or #EXTINF)`;
  - `an HLS stream playlist, not a channel list`;
  - `the playlist lists no channels; nothing was changed`.
- **Tuner:**
  - `the tuner didn't answer: {kind}`;
  - `the tuner's {discover.json | lineup} answered HTTP {n}`;
  - `the address doesn't answer as an HDHomeRun: its discover.json
    can't be read`;
  - `the tuner's lineup can't be read`;
  - `the tuner's {…} is too large`;
  - `the tuner's lineup lists no channels (run a channel scan on the
    tuner); nothing was changed`.
- **Guide:**
  - `could not fetch the guide: {kind}`;
  - `the guide's address answered HTTP {n}`;
  - `the guide is larger than 256 MB`;
  - `the guide's gzip data can't be read`;
  - `the guide came in an encoding Parlour doesn't read`;
  - `the guide's address isn't an http or https address`;
  - `the guide source's User-Agent can't be sent as a header`;
  - `the file isn't an XMLTV guide`;
  - `the guide is not well-formed XML`;
  - `the guide ends before its last element is closed (cut off?)`;
  - `the guide is larger than 512 MB once unpacked`;
  - `the guide lists no channels; nothing was changed`.
- **Logo:**
  - `the logo's address isn't an http or https address`;
  - `could not fetch the logo: {kind}`;
  - `the logo's address answered HTTP {n}`;
  - `the logo is larger than {n} MB`;
  - `the logo isn't a JPEG, PNG, WebP or GIF image`;
  - `the artwork cache can't be written`.

### 18.2 Activity

The web's Activity filter has a **Live TV** choice.

| Kind | By | Sentence |
|---|---|---|
| `livetv.refreshed` | system | `Live TV source {source} ({library}) refreshed: {n} streams: 2 new, 1 changed, 1 gone, 1 back; 2 channels added; 2 tuners`, or `…refreshed: unchanged since the last refresh` |
| `livetv.failed` | system | `Live TV source {source} ({library}) wasn't refreshed: {reason}. Nothing was changed` |
| `livetv.uploaded` | admin | `{admin} uploaded a playlist for Live TV source {source} ({library}): {report}` |
| `livetv.source_added` | admin | `{admin} added Live TV source {name} ({library}), carrying every channel \| chosen channels`; a tuner: `…added Live TV tuner {name} ({library}) (HDHomeRun {id}, {n} tuners), carrying …`; the preset: `{admin} added Dispatcharr's playlist as Live TV source {name} ({library}), carrying …` |
| `livetv.source_changed` | admin | `{admin} changed Live TV source {name} ({library}): renamed from …, a new address, the User-Agent, the most streams at once, the refresh schedule, carrying … ({n} channels added)`, naming only what differs |
| `livetv.source_removed` | admin | `{admin} removed Live TV source {name} ({library}): {n} streams, {n} channels removed` |
| `livetv.guide_refreshed` | system | `Live TV guide {source} ({library}) refreshed: {n} channels, {n} programmes (… new, … gone, … back); {n} of {n} channels matched`, or `…unchanged since the last refresh` |
| `livetv.guide_failed` | system | `Live TV guide {source} ({library}) wasn't refreshed: {reason}. The old guide is kept` |
| `livetv.guide_uploaded` | admin | `{admin} uploaded a guide for Live TV guide {source} ({library}): {report}` |
| `livetv.guide_source_added` | admin | `{admin} added Live TV guide {name} ({library}), priority {p}[, as suggested by playlist {playlist}]`; the preset: `{admin} added Dispatcharr's guide as Live TV guide {name} ({library}), priority 0` |
| `livetv.guide_source_changed` | admin | `{admin} changed Live TV guide {name} ({library}): …` (`priority 1 → 0`, …) |
| `livetv.guide_source_removed` | admin | `{admin} removed Live TV guide {name} ({library}): {n} guide channels and {n} programmes removed` |
| `playback.start` | viewer | `{user} started watching {number} {name} (live TV)` |
| `playback.stop` | viewer | `{user} stopped watching {number} {name}` |
| `playback.stopped_by_admin` | admin | `{admin} stopped {viewer}'s playback of {number} {name}` |

- **Details.** Each detail names the source by id and name.
  - Refresh entries carry `trigger` (`schedule`, `manual` or `upload`)
    and `outcome`; a failed one also carries `consecutive_failures` and
    `schedule_stopped`.
  - The preset's entries carry `"preset": "dispatcharr"`.
  - The playback entries carry `channel_id`.
- **No entry** is written for channel edits, ticks or links set by hand.

### 18.3 Notices

| Key | Severity | Summary |
|---|---|---|
| `livetv_source_failing:{source id}` | warning from 3 failures in a row; error from 24 | `Live TV source {source} ({library}) has failed {n} refreshes in a row` (`; its scheduled refresh has stopped` at 24) |
| `livetv_guide_failing:{guide source id}` | the same | `Live TV guide {source} ({library}) has failed {n} refreshes in a row; the old guide is kept` (`; its scheduled refresh has stopped` at 24) |

- **Details.** The detail carries the source's id, name and library, the
  count, the last error and `schedule_stopped`. The guide's also carries
  `library_id`.
- **Links.** The web links the source's page, or the guide page.
- **Clearing.** A notice resolves at the next reconcile once the
  source is under 3 failures in a row (a refresh that succeeds resets
  the count) or is removed.

## 19. Refusal sentences, by status

The admin and viewer refusals not already in §17's tables. They are
JSON with the code for the status (§11).

**404 `not_found`:**
- `no such library`, `no such source`, `no such guide source`, `no
  such channel`, `no such programme`. A malformed id in the path is the
  same 404 everywhere, playback-info's and the HLS's included (§17;
  those two were the framework's plain-text 400 until the review/fix
  loop, LTV9 discrepancy 3).
- `no logo cached for that channel`, `no icon for that programme`.
- `no such route` (an admin route asked by a non-admin).

**400 `bad_request`, sources** (`livetv_admin`):
- `Only a Live TV or radio library has channels.`
- `A source is an M3U playlist ("m3u") or an HDHomeRun tuner ("hdhomerun").`
- `A source needs a name.` / `A source's name can be at most 200 characters.`
- `The address must be a full http or https address.`
- `The tuner's address must be an IP address or host name (with a port if it needs one), or a full http address such as an HDHomeRun link.`
- `The User-Agent must be plain text, at most 500 characters.`
- `A tuner's most streams at once is its tuner count, read from the tuner; it can't be set.`
- `The most streams at once is 0 (no limit) or more.`
- `The selection mode is "all" (carry every channel) or "chosen" (carry the ones you tick).`
- `The refresh schedule must be a five-field cron expression, in UTC.`
- `That tuner can't be added: {reason}.`, where the reason is one of
  §18.1's tuner sentences (e.g. `the tuner didn't answer: could not
  connect`).
- `This kind of source isn't refreshed.`
- `That file can't be used: {reason}.`, where the reason is one of
  §18.1's playlist sentences from `not an M3U playlist…` on, or
  `the playlist is larger than 64 MB`, or `the playlist's gzip data
  can't be read`. For a tuner the reason is `only an M3U source takes a
  playlist file`, so the whole message reads `That file can't be used:
  only an M3U source takes a playlist file.` *Fixed in the review/fix
  loop, 2026-12-02 (LTV9 discrepancy 1); it used to end in two full
  stops.*

**400, selection and channels:**
- `Name the streams: by id, by group, or with filters.`
- `The filters can't be used: {reason}.`, where the reason is one of:
  - `at most 50 filters can be used at once`;
  - `filter {n} has no pattern`;
  - `filter {n}'s pattern is longer than 500 characters`;
  - `filter {n}'s pattern isn't a regular expression Parlour can read`.
- `Some of those streams aren't this source's.` / `Some of those streams aren't this library's.` / `Some of those channels aren't this library's.`
- `A channel needs a name.` / `A channel's name can be at most 200 characters.` / `A group's name can be at most 200 characters.`
- `A channel number is a whole number up to 6 digits, or two of them with a dot (such as 5.1).`
- `Name at least one {stream | channel}.` / `At most {50 | 10000} {streams | channels} can be used at once.` / `A {stream | channel} is named twice.`
- `A channel can't be merged into itself.` / `A channel can fail over across at most 50 streams.`
- `Say which group (null for none).` / `Say which number to start from.` / `Channel numbers go up to 999999.`

**400, guide** (`livetv_guide`):
- `Only a Live TV library has a guide.`
- `A guide source needs a name.` / `A guide source's name can be at most 200 characters.`
- `The guide's address must be a full http or https address.`
- `The priority is a whole number from 0 to 1000; lower comes first.`
- `Give the guide's address, or pick one a playlist suggests.` / `That playlist no longer names this guide.` / `The playlist couldn't be read: {reason}.`
- `That file can't be used: {reason}.`, where the reason is one of
  §18.1's guide sentences from `the file isn't an XMLTV guide` on.
- `The search is too long.`
- `That guide channel isn't one of this library's guides.` / `Pick the guide channel to link.` / `Only a link by hand names a guide channel.`

**400, the Dispatcharr preset:**
- `Give Dispatcharr's {M3U | EPG} link (its Channels page lists it).`
- `Dispatcharr's {M3U | EPG} link must be a full http or https address.`
- `The M3U and EPG links are the same address; Dispatcharr gives one of each.`

**400, viewer routes:**
- `select a profile first`.
- `` `from` must be an RFC 3339 time `` / `` `to` must be an RFC 3339 time ``.
- `the guide's end must come after its start` / `the guide covers at most 36 hours at a time`.

**409 `conflict`:**
- `This library already has a source called {name}.` / `This library already has a guide source called {name}.`
- `Number {n} is already {holder}'s.`
- `This source carries every channel ("all"); switch it to "chosen" to tick channels.` (a tick on an `all` source)
- `That would leave a stream of a source that carries every channel ("all") on no channel. Hide the channel instead, or switch the source to "chosen".` (a failover edit, a bulk remove, or an untick on an `all` source that would leave an available stream uncarried)

## 20. What is not there

Each of these is absent on this branch, by decision or because it was
left for later:
- **No recording, DVR or timeshift storage** (D42 (e)). The only window
  is the runner's 24 seconds.
- **No direct path.** Every client gets the server's HLS (D44).
- **No choice of quality.** A channel is copied, or converted to one
  quality (D151).
- **No network discovery** of tuners, and no SiliconDust cloud guide
  (`DeviceAuth` isn't read).
- **No Dispatcharr API client**: the preset only stores its two links.
- **No per-channel grants.** Access is the library grant plus "hidden".
- **No stored filter rules, and no "new" flag.** Filters tick when
  pressed. "New" is a stream on no channel.
- **No radio in Part 1 and Part 2.** Internet radio is LTV10, a
  library kind of its own on the same tables and runner, documented in
  Part 3 (§21–§22). Radio has no guide, and no OTA tuner or SDR.
- **No "set by hand" flag** for a channel's name or group. Renames stick
  by LTV3's follow-the-old-value rule.
- **No Live TV in format v1** beyond the library and its grants.
  Channels are proposed for format v2 (`docs/IMPORT-EXPORT.md` §17).

---

# Part 3 — radio (LTV10)

*Added 2026-12-02 by LTV10, from the code on its branch. The design
record is `TODO.md`, Phase 13, LTV10 (its spec, Done note and
readings). The rules are in `crates/catalog/src/radio.rs` (ICY, the
address check, radio-browser.info), `crates/server/src/radio.rs` (the
routes) and `crates/server/src/live_runner.rs` (its "Radio (LTV10)"
part).*

## 21. Radio: the admin guide

### 21.1 From nothing to listening

1. **Make a radio library.** On Server → Library, add a library of
   kind **Radio** (it has no folders), and grant it to each profile that
   should listen (Server → Users → Library access). The rules are a
   Live TV library's (§2): the library API refuses folders ("a radio
   library has no folders: its stations come from its sources"), and the
   kind can't change ("a library can't change to or from radio; create a
   new library instead").
2. **Add stations.** On Server → Live TV → Radio stations
   (`/admin/livetv/radio`), add stations in either of two ways:
   - **By address.** Give a name, the stream's address (an
     Icecast/Shoutcast MP3 or AAC stream, or an HLS `.m3u8`), and
     optionally a group.
   - **From radio-browser.info.** Search by name, optionally with a
     two-letter country and a tag, and press **Add** on a result.

   An **M3U playlist of stations** is a source like a Live TV one: on
   Server → Live TV, pick the radio library and use "An M3U playlist of
   stations" (§3.1, §7 apply as written).
3. **Listen.** A profile with the grant sees **Radio** in the sidebar
   (Stations; one entry per radio library when it has several). It
   stars stations and plays one on the page.

Nothing is added by itself (D42 (f)). A radio library starts empty, and
radio-browser.info is asked only when the admin searches, adds a result,
or a listener starts a station that came from it (§21.3).

### 21.2 Where radio lives

A station is a channel of a radio library, in the tables Live TV uses
(§2). So everything about channels applies to stations:
- **Edit stations** (the channels page, §5) renames, numbers, groups,
  hides and orders them, and sets failover across streams.
- **Fetch logos** caches their icons (§5).
- A source's `max_streams` limits them (§9).

Two things set radio apart:
- **A station never appears among TV's channels**, in the guide or in
  channel up/down. Those read `livetv` libraries only.
- **Radio has no guide.** The guide's routes refuse a radio library
  (`Only a Live TV library has a guide.`).

A radio library's sources are:
- **M3U playlists of stations** (`m3u`). They are refreshed by D43
  exactly as a Live TV playlist is. The identity key is LTV2's
  (`tvg-id`, else the name within its group, with the URL as the
  second match).
- **The station list** (`stations`). This is the stations added by
  hand. There is one per library, made by the first station added and
  named "Stations" (or "Stations 2" and so on, when the name is
  taken). It has **no address**, and it is never refreshed: it has no
  "Refresh now", no schedule and no upload. It carries every station
  it holds. Server → Live TV lists it as "station list (added by hand;
  never refreshed)". Its name, User-Agent and limit can be changed, and
  removing it removes its stations.
- A tuner and the Dispatcharr preset are refused in a radio library.

A station's **identity key** depends on how it was added:
`radio-browser:<stationuuid>` from the directory, else `name:` LF
`<name>`. The list is never refreshed, so the key only stops the same
station being added twice. The same `stationuuid`, or the same
address, is a 409.

### 21.3 Adding stations

- **By address.** Parlour reads the address once when it is added
  (10 s, a few kilobytes, then closed), so a mistake is said on the
  form:
  - Taken: a 2xx stream (any body that isn't text), or an HLS
    playlist (`#EXTM3U` with `#EXT-X-` tags).
  - Refused: no answer, an error status, an HTML page, and a station
    playlist file (`.pls`, or an M3U that isn't HLS). Give the stream's
    own address, or add an M3U of stations as a playlist source.
  - The address may be on the home network, as a tuner's may.
- **From radio-browser.info.** The search runs on the server, with
  Parlour's User-Agent (`Parlour/<version> (+https://github.com/nuniesmith/parlour)`),
  as radio-browser asks. It sends working stations only
  (`hidebroken`), the most clicked first, 25 at most.
  - **A result** shows its host (never its address), codec, bitrate,
    country, language and tags. It shows "the web player can't play
    this" when the directory's codec isn't AAC or MP3 and the station
    isn't HLS.
  - **Add** sends only the result's `stationuuid`. The server reads
    the station again from radio-browser (`/json/stations/byuuid/…`)
    and keeps:
    - `url_resolved`, else `url`;
    - the name;
    - the first tag, as the group;
    - the favicon, as the logo (cached by the logos pass).

    It then reads the stream once, as it does one given by its address.
    Anyone can put a station in the directory, so one at a private
    address is refused, with "didn't answer" (D181).
  - **Clicks.** radio-browser asks clients to count a click
    (`/json/url/{stationuuid}`) each time a user starts a station.
    Parlour does so from the server, without waiting, each time
    playback-info hands a profile a station that came from the
    directory.
  - **Which server.** Unless `PARLOUR_RADIO_BROWSER_BASE` pins one
    base, Parlour reads radio-browser's server list (`/json/servers`
    through `all.api.radio-browser.info`). It keeps the list for an hour
    and tries up to three servers in random order.
- **Removing a station** (Remove on the station list) removes it and
  its channel, and every listener's star on it. A playlist's station
  is removed by unticking it or removing its playlist, as on Live TV.

### 21.4 What a listener sees, and how a station plays

- **The Stations page** (`/radio`) lists **Favourites** first (this
  profile's ★ stations), then **All stations**, in channel order. Each
  station shows its logo, name and group, and while anyone is
  listening, what it is playing. A group filter appears when there are
  groups. Admins also see hidden stations, marked "Hidden".
- **Favourites are each profile's own.** A ★ is never the admin's, and
  is never shared between profiles. TV channels have no favourites
  (Phase 13 reading 11).
- **Playing** happens in a player bar at the foot of the page. It
  shows the logo, the name, what is playing (asked every 10 s), and
  play/pause, stop, mute and volume. It uses LTV6's playback-info and
  HLS, with hls.js first, in an `<audio>` element. It sends the same
  session reports as the live player (start once it plays, progress
  every 10 s, stopped on a switch or on leaving), so a station is in
  Now Playing, as "Listening · radio", and the admin stop works.
  - **A station that stops** is asked for once more, at most once a
    minute; then the bar offers "Try again".
  - **A refused station** shows the server's reason.
- **The runner** (§9) carries a station as audio-only HLS:
  - It copies the first audio stream alone (`-map 0:a:0 -vn`), so an
    MP3's cover art isn't treated as a picture. playback-info's
    `video` is `null`.
  - It asks the stream for ICY metadata (`Icy-MetaData: 1`). TV
    streams are never asked.
  - When the answer has `icy-metaint`, Parlour takes the metadata out
    of the stream before ffmpeg reads it. It keeps the latest
    `StreamTitle` as **what is playing**, in memory only: never
    logged, stored or put in Activity. The title is UTF-8, else
    Latin-1, trimmed, at most 256 characters.
  - HLS stations and streams without ICY metadata show no title.
- **Codecs.** The web player plays AAC and MP3 (§9). Opus is converted to
  AAC for the web (D151). Vorbis and FLAC are made AAC in the run itself, for
  every player, because MPEG-TS can't hold them.

## 22. Radio: the API contract

Conventions are §11's. Admin routes answer non-admins with the admin
404. Viewer routes need a web session with a profile, or a device token, and
follow LTV6's access rule:
- a grant to the station's library, and the station not hidden;
- or an admin.

Anyone else gets a 404, or an empty list.

### 22.1 Admin: stations

- `GET /api/v1/admin/livetv/libraries/{id}/stations`
  - **What it lists.** The radio library's station list, by name. It
    has only the stations added by hand; a playlist's stations are
    LTV4's.
  - **Each station:**

    ```json
    {"id": "<stream id>", "channel_id": "<channel id>", "name": "Harbour FM",
     "group": "News", "host": "stream.example.test:8000", "credentials": false,
     "stationuuid": null, "has_logo": false, "available": true,
     "created_at": "2026-12-02T15:00:00Z"}
    ```
  - **Refusals.** 400 `Only a radio library has stations.` for a Live
    TV library, and 400 `Only a Live TV or radio library has channels.`
    for any other kind.
- `POST /api/v1/admin/livetv/libraries/{id}/stations` adds a station
  (201: the station above, plus `source_id`, the station list's id).
  - **By address:** `{"name", "url", "group"?}`.
  - **From radio-browser:** `{"stationuuid"}`.
  - **Refusals:**
    - 400 when both forms are mixed: `Add a station either from
      radio-browser.info (its id) or by its address and name, not
      both.`
    - 400 for a name, address or group that fails its check (below).
    - 400 `That isn't a radio-browser.info station id.`
    - 404 `radio-browser.info doesn't list that station.`
    - 400 `radio-browser.info lists no http or https stream for that
      station.`
    - 409 `That station is already in the list, as {name}.`
    - 502 when radio-browser fails (below).

  The first add makes the station list. Activity:
  `livetv.station_added`.
- `POST /api/v1/admin/livetv/libraries/{id}/stations/search`
  `{"query", "country"?, "tag"?}` answers 200 with up to 25 results:

  ```json
  {"stationuuid": "6f1c2d3e-…", "name": "Lighthouse Radio",
   "host": "stream.example.test", "codec": "MP3", "bitrate": 128, "hls": false,
   "countrycode": "CA", "language": "english", "tags": ["oldies", "pop"],
   "votes": 12, "clickcount": 40, "last_check_ok": true, "playable": true,
   "added": false}
  ```

  The search sends nothing to radio-browser for a refused query.
- `DELETE /api/v1/admin/livetv/stations/{id}` takes the stream's id.
  - **Answers.** 200 `{"channels_removed": n}`, or 404 `no such
    station` for anything not on a station list.
  - **What goes.** The stream, its channel when it has no other
    stream, and every profile's star on it.
  - **Activity:** `livetv.station_removed`.

**Changes to LTV4's source routes for radio:**
- `GET/POST …/libraries/{id}/sources` take a radio library.
- **Refused on add:**
  - `"kind": "hdhomerun"` in a radio library: 400 `A radio library's
    sources are M3U playlists of stations, and its station list: add
    single stations on the Radio stations page.`. The Dispatcharr
    preset is refused with the same sentence.
  - `"kind": "stations"` in any library: 400 `The station list is made
    by adding a station to a radio library, not as a source.`.
- **The source object** of a station list has `kind: "stations"`,
  `host: null`, `credentials: false`, `selection_mode: "all"` and
  `next_refresh_at: null`.
- **On a station list:**
  - `PUT` refuses an address, `"selection_mode": "chosen"` or a changed
    schedule (400 `The station list has no address or schedule, and
    carries every station it holds; only its name, User-Agent and limit
    can change.`).
  - "Refresh now" is 400 `This kind of source isn't refreshed.`.
  - The upload is 400 `That file can't be used: only an M3U source
    takes a playlist file.` (one full stop since the review/fix loop's
    fix of LTV9 discrepancy 1).

### 22.2 Viewer: stations, favourites, now playing

- `GET /api/v1/radio/stations?library=` returns every radio library's
  stations (or one library's), in channel order:

  ```json
  {"id": "<channel id>", "library_id": "…", "number": null, "name": "Harbour FM",
   "group": "News", "logo_url": "/api/v1/livetv/channels/…/logo", "hidden": false,
   "favourite": true,
   "now_playing": {"title": "Harbour Band - First Light", "since": "2026-12-02T15:01:00Z"}}
  ```

  - `logo_url` is Parlour's route, never the station's.
  - `now_playing` is `null` unless the station is playing for someone
    and its stream named a title.
  - A Live TV library's id, or a profile with no grant, gets `[]`.
- `GET /api/v1/radio/stations/{id}/now-playing` returns `{"title",
  "since"}`, both `null` when there is nothing.
- `PUT` / `DELETE /api/v1/radio/stations/{id}/favourite` answer 204.
  They are idempotent and apply to this profile only.
- On all three, a TV channel's id, a hidden station (for a viewer), or
  a malformed id gets 404 `no such station`.

**Playback** is §17 unchanged. playback-info for a station gives
`video: null` and the audio codec (`mp3`, `aac`). Reports take
`channel_id`.

### 22.3 Refusal sentences

**400 — adding a station**, from the check of its address (also of one
from radio-browser.info):
- `The station's address must be a full http or https address.`
- `The station didn't answer: could not connect.`
- `The station didn't answer in time.`
- `The station answered HTTP {n}, not a stream.`
- `The station sent nothing.`
- `That address is a web page, not a stream. Give the stream's own address.`
- `That address is a playlist file (.pls or .m3u), not a stream. Give the stream's own address, or add an M3U of stations as a playlist source.`
- `A station needs a name.`
- `A station's name can be at most 200 characters.`
- `A group can be at most 200 characters.`

**400 — searching:**
- `Enter a station's name to search for.`
- `A search is at most 200 characters.`
- `That looks like a stream's address, so it wasn't sent to radio-browser.info. Add it under “Add a station by its address” instead.`
- `A country is two letters, such as US, CA or GB.`
- `A tag is at most 100 characters.`

**502 — radio-browser failing.** The sentence is one of the four
below, with a full stop added:
- `radio-browser.info couldn't be reached: {could not connect | it took too long | the request failed}`
- `radio-browser.info answered HTTP {n}`
- `radio-browser.info sent an answer larger than 2 MB`
- `radio-browser.info sent an answer Parlour can't read`

**Activity** (category `livetv`):
- `{admin} added radio station {name} ({library}) from radio-browser.info`,
  or `… from its address`. The detail is `library`, `station`,
  `stream_id` and `stationuuid`.
- `{admin} removed radio station {name} ({library})`.

Neither the address nor a title is ever written.

**What radio doesn't have:** a guide or EPG, recording, an OTA tuner or
SDR, a published M3U, `.pls` parsing, HLS ID3 titles, Shoutcast v1's
`ICY 200 OK` status line (not HTTP; it reads as "could not be reached"),
radio-browser votes, and favourites for TV channels.
