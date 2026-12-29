# Parlour audio API — the contract for native clients

*CL6, written 2026-11-30 from the code on `main` after CL1–CL5 (PRs
#56–#60).*

This is the server API that Parlour's own audio apps sync against: the
iOS app (Phase 6) and the Android / Fire TV app (Phase 3). With it, an
app can do the Phase 12 loop from this page alone:
- sign in once;
- catch up in one sync call after a week offline;
- push its progress back without clobbering newer progress from another
  device.

Client code is out of scope here; this page is the server's side only.

- **Where this comes from.** The design record is
  `AUDIOBOOKS-PODCASTS.md`, "Phase 12 — Audio clients", sections CL1–CL5
  (and AB8, AB10, AB11, POD5 and POD8 before them).
- **Code first.** The code is the truth. Every route, field, enum
  value, status and example below was checked against
  `crates/server/src/` and `crates/playback/src/lib.rs`. Most examples
  were also run against a private loopback instance of `main`. Where the
  code and the spec differ, this page follows the code, and the
  difference is a CL6 reading in the spec, for the owner's veto.
- **What binds it.** D7 (tokens stored hashed), D26 (Parlour's own
  clients only, so there is no compatibility surface), D33 (offline is
  in; ABS's offline behaviour), D35 (what syncs), D41 (the explicit
  flag), D12 (client families).

Contents:
1. [Conventions](#1-conventions)
2. [The whole loop, in order](#2-the-whole-loop-in-order)
3. [Sign in once: device tokens (CL1)](#3-sign-in-once-device-tokens-cl1)
4. [One sync call (CL2)](#4-one-sync-call-cl2)
5. [Playing: details, stream URLs and audio profiles (CL5)](#5-playing-details-stream-urls-and-audio-profiles-cl5)
6. [Listening sessions (AB8, CL3)](#6-listening-sessions-ab8-cl3)
7. [Offline (CL4, CL5)](#7-offline-cl4-cl5)
8. [Progress, bookmarks, playlists, collections (D35)](#8-progress-bookmarks-playlists-collections-d35)
9. [Errors](#9-errors)
10. [What the apps' first device tests must check](#10-what-the-apps-first-device-tests-must-check)

---

## 1. Conventions

- **Paths.** Every path is under `/api/v1` on the server's own address
  (port 8585 by default). A `GET` route also answers `HEAD`.
- **Bodies.** Requests send JSON with `Content-Type: application/json`.
  Answers are JSON unless a route says otherwise (stream bytes, and
  503 / 302 answers).
- **Values.**
  - Ids are UUIDs.
  - Times are RFC 3339. The server answers in UTC, with fractional
    seconds of varying length (database times to the microsecond,
    `urls_expire_at` to the nanosecond), so parse them as RFC 3339.
  - Positions and lengths are integer milliseconds (`…_ms`). A book's
    positions are **book-global**: from the start of the first track,
    not of the current one.
- **Errors** are `{"error": {"code": "…", "message": "…"}}` with the
  HTTP status (§9). That includes a body the framework can't read at
  all. Since the review/fix loop (2026-12-02; CL6 reading 2) these are
  JSON too, with the same status as before:
  - 400 `bad_request`: not JSON;
  - 422 `unprocessable`: a missing or mistyped field;
  - 415 `unsupported_media_type`: no JSON content type.

  The `message` is the framework's own sentence. Branch on the status
  and `code`; the `message` is for people. (Before 2026-12-02 these
  three were plain text; an app that branched on the status sees no
  difference.)
- **In the examples on this page:**
  - `…` marks a value or field left out;
  - `<redacted>` stands for a credential;
  - `5d0c…`-style ids are shortened UUIDs.

  No example holds a real token or password.

**Stability.** This is contract version 1 under `/api/v1`. Additive
changes (a new field, a new enum value in a field documented as open,
a new route) may happen without notice, so clients ignore what they
don't know. Removing or renaming anything, or changing what a status
means, needs a new contract and a DECISIONS entry (CL6 reading 9).

**Changes under that rule since the contract was written** (all
additive; the statuses are unchanged):
- **2026-12-02, review/fix loop.** The framework's 400 / 415 / 422
  answers are JSON (above), and a failed AAC copy is 500
  `conversion_failed` instead of 500 `internal_error` (§5.6).
- **2026-12-27, D173.** A request can name its profile, and is refused with a
  412 when another one is in use (§3.3). Without the header nothing changes.

---

## 2. The whole loop, in order

What an app does, with the section for each step. Steps 1–3 and 7–10
are the Phase 12 "Done when".

1. **Sign in** with the username and password, pick a profile, and keep
   the device token (§3). That is the only time the app needs the
   password.
2. **First sync:** `GET /sync` with no cursor. The answer is the
   profile's whole state, with `reset: true`. Keep its `cursor` (§4).
3. **Browse and play:**
   - books through `GET /audiobooks…`, the show pages through
     `GET /podcasts…`;
   - the details with `?client=<your profile>`, for each file's stream
     URL and decision (§5);
   - report the listen (§6), and write progress as it moves (§8).
4. **Download for offline:** `GET …/download?client=<profile>`. Fetch
   each file with Range, check its SHA-256, and keep the `version` (§7).
5. **Offline:**
   - play the local files;
   - record each listen in a session outbox under an id the app makes;
   - keep the latest progress of each book or episode with the time the
     app made it;
   - keep bookmarks added or removed.
6. **Back online, push first:**
   - `POST /sync/progress` with the progress outbox. Take each result's
     `progress` as the app's own (§7.3).
   - `POST /listening/sessions` with the session outbox (§7.4).
   - The bookmark calls, which are safe to retry (§8.2).
7. **Then pull:** `GET /sync?cursor=<kept cursor>`. One call brings
   everything that changed while away, whatever the gap: the app's own
   pushes and other devices' changes. Apply it, and keep the new cursor
   (§4).
8. **Check downloads:** ask each downloaded book's manifest again and
   compare `version` (§7.2).

**Why it never clobbers.** Progress pushed in step 6 is applied only
when the app made it **after** what the server holds (§7.3). Older
records come back `stale`, with the newer progress to take. Sessions
never write progress at all. So a week-old phone can't rewind a book
someone went on listening to on the web.

The steps an app can't take from this page alone are in §10: what plays
on a real device. Step 4 also needs a profile the device really plays.

---

## 3. Sign in once: device tokens (CL1)

A device token is a long-lived credential for one app on one device,
acting as **one profile** of one user. It is sent as
`Authorization: Bearer <token>`.

### 3.1 Signing in

`POST /api/v1/auth/devices/sign-in` takes no credential. It runs in two
steps, and both ask for the password.

**Step 1: which profiles.** Without `profile_id`, the answer is the
account and its profiles, for the app's picker. Nothing is stored.

```http
POST /api/v1/auth/devices/sign-in
Content-Type: application/json

{"username": "jordan", "password": …, "label": "Phone"}
```

```json
200
{
  "user": {"id": "f792…", "username": "jordan", "is_admin": true},
  "profiles": [
    {"id": "afea…", "name": "jordan", "has_pin": false, "avatar_color": "#7c5cbf",
     "initial": "J", "…": "…"},
    {"id": "b310…", "name": "Kid", "has_pin": true, "…": "…"}
  ]
}
```

Step 1's `user.is_admin` is the account's own flag. A token is never an
admin, whatever the flag says (§3.3; CL6 reading 6).

**Step 2: the token.** The same body with `profile_id`, plus `pin` when
that profile `has_pin`:

```http
POST /api/v1/auth/devices/sign-in
Content-Type: application/json

{"username": "jordan", "password": …, "label": "Phone",
 "profile_id": "afea…", "pin": null}
```

```json
201
{
  "token": "<redacted: 64 lowercase hex digits>",
  "device": {"id": "0797…", "label": "Phone", "profile_id": "afea…",
             "profile_name": "jordan", "created_at": "2026-11-30T14:38:52.900497Z",
             "last_used_at": null},
  "user": {"id": "f792…", "username": "jordan", "is_admin": false},
  "profile": {"id": "afea…", "name": "jordan", "has_pin": false, "…": "…"}
}
```

| Field | |
|---|---|
| `username`, `password` | The account's. The username is matched without regard to case |
| `label` | What the app calls the device ("Phone"). 1–64 characters after trimming, need not be unique. Shown on Settings → Devices |
| `profile_id` | Step 2 only: one of this account's profiles |
| `pin` | That profile's PIN, when `has_pin` |

**Store `token` safely** (Keychain, Android Keystore). It appears in
this answer and **nowhere else, ever**. The server keeps only its
SHA-256 hash.

**Failures:**
- 401 `invalid username or password`, or a disabled account;
- 401 `wrong PIN`;
- 404 `no such profile` (not this account's);
- 400 `device name must be 1-64 characters`;
- 429 `rate_limited`.

A wrong password counts against the account and the IP, and a wrong PIN
against the profile and the IP, together with those given on the web
(D181). After four failures in a row, each further one locks for 60 s,
doubling, up to an hour. A locked profile doesn't lock the account. The
429's message says how many seconds are left. There is no `Retry-After`
header.

A token can also be made on the web, under Settings → Devices, and
pasted into an app. That path (`POST /api/v1/auth/devices`) takes a web
session only.

### 3.2 Using it

Send it on every call:

```http
GET /api/v1/auth/me
Authorization: Bearer <redacted>
```

```json
200
{"user": {"id": "f792…", "username": "jordan", "is_admin": false},
 "active_profile": {"id": "afea…", "name": "jordan", "…": "…"}}
```

**How the header is judged.**
- The `Bearer` scheme is matched without regard to case.
- When an `Authorization` header is present, it **alone** is judged,
  and a cookie is ignored.
- A token that isn't 64 lowercase hex digits, or a header with another
  scheme, is a 401 (`device token not recognised`). It never falls
  back to anything else.
- `last_used_at` is refreshed at most every 5 minutes.

**Where a token is accepted** (`crate::devices::BEARER_ROUTES`, as the
code has it on 2026-11-30; CL6 reading 6): the audio listener surface
only. All paths are under `/api/v1`.

| What | Routes |
|---|---|
| who am I, sign out | `GET /auth/me`, `POST /auth/logout` |
| libraries | `GET /libraries`, `/libraries/{id}` |
| books | `GET /audiobooks`, `/audiobooks/home`, `/audiobooks/progress`, `/audiobooks/{id}`; `GET`/`PUT`/`DELETE /audiobooks/{id}/progress`; `GET /audiobooks/{id}/tracks/{index}/stream`; `GET /series`, `/series/{id}`, `/authors`, `/authors/{id}`; `GET /items/{id}/artwork/{kind}` |
| book streams | `GET /stream/{file_id}`, `/stream/{file_id}/aac.m4a` |
| bookmarks | `GET`/`POST /audiobooks/{id}/bookmarks`; `PATCH`/`DELETE /audiobooks/{id}/bookmarks/{bookmark}` |
| podcasts | `GET /podcasts`, `/podcasts/{id}`, `/podcasts/{id}/artwork`; `GET /podcast-episodes/{id}`, `…/stream`, `…/aac.m4a`, `…/chapters`; `GET`/`PUT`/`DELETE /podcast-episodes/{id}/progress` |
| listening sessions | `POST /playback/start`, `/playback/progress`, `/playback/stopped`; `GET`/`POST /listening/sessions`; `GET /listening/stats` |
| playlists | `GET`/`POST /playlists`; `GET`/`PATCH`/`DELETE /playlists/{id}`; `POST`/`PUT /playlists/{id}/items`; `DELETE /playlists/{id}/items/{entry}` |
| collections | `GET /collections`, `/collections/{id}` (read only) |
| sync | `GET /sync`, `POST /sync/progress` |
| offline | `GET /audiobooks/{id}/download`; `GET /music/albums/{id}/download` (D149); `GET`/`POST /podcast-episodes/{id}/download`; `POST /items/{id}/download` (films and episodes, D141); `GET /items/{id}/next-episodes` (D145) |

On **every other route**, a request with a bearer header is a **401**
`device tokens aren't accepted here`, as if it carried no credential.
That covers:
- every `/admin/…` route;
- account edits, and making or deleting profiles;
- device management.

Phase 3 also allows `GET /profiles`, `POST /profiles/{id}/select`,
`GET /server/addresses`, `/home`, `/search`, `/libraries/{id}/items`,
`/libraries/{id}/filters` (D127),
`/items/{id}` and `POST /items/{id}/playback-info`. The media player
uses the signed URLs in that response without sending the device token.

D124 adds the profile's own marks and tastes: `POST /items/{id}/mark`,
`PUT`/`DELETE /items/{id}/feedback`, `GET /feedback`,
`GET /recommendations`, `POST /recommendations/{id}/open` and
`GET`/`PUT /recommendations/genres`. `PATCH /profiles/{id}` works for the
token's active profile only: another profile is a 404, and `pin` or
`clear_pin` is a 400.

D125 adds asking for titles: `GET /discover/{kind}`, `GET`/`POST /requests`,
`POST /requests/books`, `GET /requests/search`, `GET /requests/seasons/{id}`
and `GET`/`DELETE /requests/notifications`. `GET /requests` lists the
token's own profile only.

D126 adds Live TV and radio: `GET /livetv/channels`, `/livetv/channels/{id}`
with its `/logo` and `/playback-info`, `GET /livetv/guide`,
`GET /livetv/programmes/{id}` and its `/icon`, `GET /radio/stations`,
`GET /radio/stations/{id}/now-playing` and
`PUT`/`DELETE /radio/stations/{id}/favourite`. Hidden channels stay hidden.

A token also reads, adds to and clears its own profile's recent searches:
`GET`, `POST` and `DELETE /search/recent`, and `DELETE /search/recent/{id}`.

### 3.3 What a token is

- **One profile.** It acts as the profile chosen at sign-in, and
  reaches exactly what that profile reaches:
  - its grants (libraries);
  - its D41 explicit flag;
  - its progress, bookmarks, playlists, listening sessions and stats.

  `POST /profiles/{id}/select` changes that selection on this device
  only. Protected profiles require a PIN, with the web's rate limit.

  **Name the profile with every request (D173),** in the header
  `X-Parlour-Profile: <profile id>`. The answer to a `select` can get lost,
  and then the server acts as another profile than the app shows. With the
  name it never does: it answers as that profile, or with a 412
  `other_profile` when the token is on another one. The app then asks who is
  using it, and keeps its outboxes for the profile they belong to. What still
  plays for the profile that was left is the exception: its reports and
  places are taken until it stops. `/auth/*` and `/profiles*` don't look at
  the header.
- **Never an admin.** `is_admin` is false for a token everywhere, even
  an admin's own.
- **No expiry.** It lasts until it is revoked.

### 3.4 Signing out, and what else stops a token

`POST /api/v1/auth/logout` with the bearer **revokes the token** and
answers `200 {"ok": true}`.

Any of these also stops it; the next request is a 401
`device token not recognised`:
- the owner revokes it on Settings → Devices;
- the account's password changes (the user's own change, an admin's
  set-password, or a bundle import that brings the password);
- its profile or user is deleted.

**A disabled user's** tokens are refused while the user stays disabled,
and work again when the user is enabled.

**Stream URLs** minted under a token stop with it: a 401
`this device was signed out`, even with a cookie beside it (§5.2).

**When the app gets a 401** on a call that worked before, the token is
gone. The app keeps its outboxes, signs in again (§3.1), and sends them
under the new token. The server stored nothing from the refused calls.

---

## 4. One sync call (CL2)

`GET /api/v1/sync?cursor=<cursor>&tz=<IANA zone>` answers every change
since the cursor for the token's profile, and the cursor to send next
time. It only reads: nothing a sync does writes a row.

| Parameter | |
|---|---|
| `cursor` | The previous answer's `cursor`, as is. Leave it out (or send it empty) for everything: a first sync, or a deliberate resync |
| `tz` | The time zone the stats' days are counted in, e.g. `America/Toronto`. UTC when absent |

### 4.1 The answer

A week offline: the cursor was handed out on 2026-11-22. Long texts are
cut.

```json
200
{
  "cursor": "MS4xNzk1OTQzNzQyMTE4MjA0LjlmMmMxZTBhN2IzZDRjNTE",
  "reset": false,
  "reset_reason": null,
  "as_of": "2026-11-29T09:15:42.118204Z",
  "book_progress": [
    {"item_id": "5d0c…", "library_id": "a71e…", "position_ms": 8274000,
     "duration_ms": 61200000, "finished": false, "finished_at": null,
     "last_listened_at": "2026-11-28T21:04:10.5Z", "hidden": false,
     "updated_at": "2026-11-28T21:04:10.5Z",
     "client_updated_at": "2026-11-28T21:03:58Z"}
  ],
  "episode_progress": [
    {"episode_id": "e3b9…", "podcast_id": "c41f…", "position_ms": 0,
     "duration_ms": 3540000, "finished": true,
     "finished_at": "2026-11-27T07:31:02Z", "last_listened_at": "2026-11-27T07:31:02Z",
     "hidden": false, "updated_at": "2026-11-27T07:31:02Z",
     "client_updated_at": "2026-11-27T07:30:55Z"}
  ],
  "bookmarks": [
    {"id": "0b6d…", "item_id": "5d0c…", "position_ms": 8100000,
     "title": "The spice", "created_at": "2026-11-28T20:59:12Z",
     "updated_at": "2026-11-28T20:59:12Z"}
  ],
  "playlists": [
    {"id": "91aa…", "library_id": "a71e…", "name": "Road trip", "description": null,
     "created_at": "2026-11-23T18:00:00Z", "updated_at": "2026-11-28T19:12:00Z",
     "items": [
       {"id": "77f0…", "kind": "book", "item_id": "5d0c…",
        "added_at": "2026-11-23T18:00:05Z"}
     ]}
  ],
  "collections": [
    {"id": "3c2e…", "library_id": "a71e…", "name": "Sci-fi", "description": null,
     "created_at": "2026-11-10T12:00:00Z", "updated_at": "2026-11-25T10:00:00Z",
     "item_ids": ["5d0c…", "f9a2…"]}
  ],
  "shows": [
    {"id": "c41f…", "library_id": "0d8b…", "title": "Calm Show", "sort_title": "Calm Show",
     "author": "Calm Media", "description": "…", "language": "en", "explicit": false,
     "podcast_type": "episodic", "genres": ["Science"],
     "podcast_guid": "917393e3-…", "medium": "podcast",
     "funding": [{"url": "https://example.com/support", "text": "Support us"}],
     "value": {"type": "lightning", "method": "keysend", "suggested": null,
               "recipients": [{"name": "Host", "type": "lnaddress",
                               "address": "tips@example.com", "custom_key": null,
                               "custom_value": null, "split": 100, "fee": false}]},
     "artwork_url": "/api/v1/podcasts/c41f…/artwork?v=…",
     "created_at": "2026-11-26T09:00:00Z", "updated_at": "2026-11-26T09:00:00Z"}
  ],
  "episodes": [
    {"id": "e3b9…", "podcast_id": "c41f…", "library_id": "0d8b…",
     "title": "Episode 12", "subtitle": null, "description": "…",
     "published_at": "2026-11-27T05:00:00Z", "season": null, "episode_number": 12,
     "episode_type": "full", "duration_ms": 3540000, "length_ms": 3541880,
     "downloaded": true, "downloaded_at": "2026-11-27T06:00:11Z",
     "size_bytes": 56670208, "enclosure_type": "audio/mpeg", "value": null,
     "created_at": "2026-11-27T06:00:02Z", "updated_at": "2026-11-27T06:00:11Z"}
  ],
  "listening_sessions": [
    {"id": "4a1d…", "item_id": "5d0c…", "episode_id": null, "podcast_id": null,
     "started_at": "2026-11-28T20:20:00Z", "last_seen_at": "2026-11-28T21:04:10Z",
     "ended_at": "2026-11-28T21:04:10Z", "end_reason": "stopped",
     "start_position_ms": 5650000, "position_ms": 8274000, "duration_ms": 61200000,
     "listened_ms": 2600000, "client_name": "Parlour iOS", "client_version": "0.1",
     "device_name": "Phone", "uploaded_at": null,
     "updated_at": "2026-11-28T21:04:10Z"}
  ],
  "payments": [
    {"id": "77aa…", "podcast_id": "c41f…", "episode_id": "b0c2…",
     "show_title": "Calm Show", "episode_title": "Calm one", "action": "boost",
     "sats": 1000, "paid": 3, "failed": 0, "unconfirmed": 0,
     "message": "Lovely show", "sent_at": "2026-11-28T21:05:00Z",
     "updated_at": "2026-11-28T21:05:02Z"}
  ],
  "stats": {"time_zone": "UTC", "total_ms": 91800000, "sessions": 41,
            "days_listened": 19, "today_ms": 0,
            "days": [{"date": "2026-11-28", "listened_ms": 2600000}, "…"],
            "books": [{"item_id": "5d0c…", "title": "Dune", "has_cover": true,
                       "listened_ms": 40200000, "sessions": 17,
                       "last_listened_at": "2026-11-28T21:04:10Z"}, "…"],
            "shows": [{"podcast_id": "c41f…", "title": "Calm Show",
                       "artwork_url": "/api/v1/podcasts/c41f…/artwork?v=…",
                       "listened_ms": 3540000, "sessions": 2, "episodes": 1,
                       "last_listened_at": "2026-11-27T07:31:02Z"}]},
  "deleted": [
    {"kind": "bookmark", "id": "1e77…", "deleted_at": "2026-11-24T12:00:00Z"},
    {"kind": "episode", "id": "b0c3…", "deleted_at": "2026-11-26T03:00:00Z"}
  ]
}
```

### 4.2 Applying it

- **Upsert each entry by its id.** Each list holds the whole current
  state of every thing of its kind that changed. Progress has no id of
  its own: a book's is keyed by `item_id`, an episode's by `episode_id`.
- **Playlist items** (books, episodes or songs) carry `item_id` for a book or song, or
  `episode_id` for an episode. The other key is left out. An entry the
  profile can't reach is left out of `items`. Playlists of films and shows'
  episodes aren't here (D189): read them from `/playlists`.
- **`deleted`** names what is gone since the cursor, by `kind` and `id`.
  The kinds:
  - `book_progress` and `episode_progress` (the id is the book's or
    the episode's);
  - `bookmark`, `playlist`, `collection`, `show`, `episode`;
  - `listening_session`.

  A `show` tombstone takes its episodes with it. An answer never holds
  both a tombstone and a live entry for one thing: progress cleared and
  started again arrives alive.
- **`stats`** is `GET /listening/stats`'s answer (§6.3). It is there
  when any session changed and on every reset, and `null` otherwise.
- **`reset: true`** means the answer is the profile's **whole** state up
  to `as_of`, and `deleted` is empty. The app **replaces** what it holds
  of every kind. `reset_reason` says why:

  | `reset_reason` | Why |
  |---|---|
  | `no_cursor` | No cursor sent |
  | `other_version` | A cursor of another format version |
  | `scope_changed` | The profile's reach changed (a grant given or taken, D41 switched, a show marked or unmarked explicit), or the cursor is another profile's |
  | `expired` | The cursor is older than the 90 days of tombstones |
  | `ahead` | The cursor is later than the server's clock: a restored or moved database, or the clock gone back |

- **Nothing new:** every list empty, `stats: null`, `reset: false`, and
  a fresh cursor. Keep the fresh one.
- **Garbage cursor** (not one this server made): **400**
  `cursor not recognised; sync without one to get everything`. Drop the
  cursor and sync without one.

### 4.3 What the cursor promises

- **Opaque.** Don't parse it; send it back as is.
- **Lossless and exact.** Every change is in exactly one answer: none
  skipped, none sent twice.
- **About a second late.** The answer is complete up to `as_of`, which
  trails the server's clock by at least a second, and longer while a
  write transaction is still open. A write the app has just made may
  arrive in the *next* sync rather than this one. It arrives in every
  device's sync, the writer's own included.
- **Not paged.** One call carries every change, however long the gap.
  A week offline is one call. A first sync of a big library can be a
  few MB.
- **90 days.** Tombstones are kept 90 days. A cursor older than that is
  an `expired` reset, so the app is never left holding something
  deleted.

### 4.4 What the feed doesn't carry

- **Books themselves.** The feed carries book progress, bookmarks and
  ids, not the books. Get book details from `GET /audiobooks`,
  `GET /audiobooks/{id}`, series and authors. A book added on the server
  is therefore not announced in the feed (CL6 reading 3).
- **Stream URLs.** Their tokens last 6 hours, and a sync answer is kept
  longer. Ask the detail or the manifest when playing or downloading
  (§5, §7).
- **Publisher addresses.** No feed, enclosure, chapters or transcript
  URL. A paid feed's address can hold a private token. A show's `funding`
  links and `value` recipients are the two exceptions (D52): they are there
  to be shown.
- **People (D161).** A show's and an episode's detail list `people: [{name,
  role}]`, from the feed. An episode without its own names the show's. The
  feed's links and pictures of them stay out, as above.
- **An episode's transcripts.** `GET /podcast-episodes/{id}` lists them as
  `transcripts: [{id, language, kind, ready, timed}]`, with `kind` either
  `captions` or `transcript`. Offer the ones that are `ready`: the server
  fetches one format per language, so the others usually stay `false`.
  - `GET /podcast-transcripts/{id}` answers
    `{id, episode_id, passages: [{start_ms, end_ms, speaker, text}]}`. Any
    of the first three can be `null`; `text` is plain text, never HTML.
    `?format=vtt` answers the timed passages as WebVTT, or 404 when `timed`
    is `false`. An id that isn't `ready` is a 404.
  - `GET /podcasts/transcript-search?q=&library_id=` answers the episodes
    where one passage has every word of `q`, newest first, at most 50:
    `[{episode_id, podcast_id, show_title, artwork_url, title, published_at,
    transcript_id, passage, start_ms, speaker, mentions,
    snippet: [{text, hit}]}]`. `passage` is the index into that transcript's
    `passages`. Fewer than 2 characters answers `[]`.
- **On-device state** (D35): the Up Next queue, playback speed, sleep
  timer and skip intervals (§8.4).
- **Credentials**, anywhere.

**Podcast payments (`value`).** An episode's `value` is its own block, and
`null` means its show's applies. `GET /podcast-episodes/{id}` has already
chosen. Empty `recipients` means there is nobody to pay: offer nothing, and
don't fall back to the show (D132).

**Who sees what.** The feed shows exactly what the per-resource routes
show the same profile:
- its own progress, bookmarks, playlists and sessions;
- books, shows, episodes and collections only in libraries it has a
  grant on;
- with D41 off, no explicit show, its episodes, or their progress,
  sessions, playlist entries or tombstones.

---

## 5. Playing: details, stream URLs and audio profiles (CL5)

### 5.1 Name your profile: `?client=`

The app names its **audio capability profile** on every route that
decides a stream. The server never guesses from a User-Agent
(ARCHITECTURE §4).

| `?client=` | Who sends it | Audio profile | Answers name it |
|---|---|---|---|
| `web` | the web UI (every browser) | browsers | `web` |
| `ios` | the iOS / iPadOS app | Apple (AVPlayer) | `ios` |
| `tvos` | an Apple TV app | Apple (AVPlayer) | `tvos` |
| `android` | the Android phone / tablet app | Android (ExoPlayer) | `android` |
| `androidtv` | the Android TV build (Fire TV included, D12) | Android (ExoPlayer) | `androidtv` |
| `firetv` | alias of `androidtv` | Android (ExoPlayer) | `androidtv` |

- **Exact match, lower case.** A Fire TV build should send `androidtv`;
  `firetv` is accepted and answered as `androidtv`.
- **No name:**
  - the details answer original files with `plan: null`, as before CL5
    (AB3);
  - the manifests list original files, as CL4 built them.
- **Anything else** is a **400** on every audio route, with one message:

  ```json
  400
  {"error": {"code": "bad_request",
             "message": "unknown client profile \"IOS\" (web, android, androidtv, firetv, ios, tvos)"}}
  ```

  That covers a wrong case, an empty `?client=` and a made-up name.

**Routes that take `?client=`:**

| Route | What it gives with a name |
|---|---|
| `GET /audiobooks/{id}` | a `plan` per track; `stream_url` is the AAC copy where needed; starts the copy for the track you'll resume in |
| `GET /podcast-episodes/{id}` | a `plan`; the copy's URL where needed; starts the copy |
| `GET /podcasts/{id}` | each downloaded episode decided as above; starts nothing |
| `GET /playlists/{id}` | episode entries decided as above. Book entries carry no tracks, so no plan: open the book's detail to play it |
| `GET /audiobooks/{id}/download`, `GET /podcast-episodes/{id}/download`, `GET /music/albums/{id}/download` | each file decided; a file the profile can't play is listed as its AAC copy (§7.2) |

The stream routes themselves ignore `?client=`. The URL you were given
already says which bytes you get.

The book detail and the episode route also remember the plan for Now
Playing, per profile and item, for 6 hours.

### 5.2 Stream URLs and their tokens

Every `stream_url` (and every manifest `url`) carries an HMAC **stream
token** in its query string:
`/api/v1/stream/8c1b…?token=<redacted>`.

- **No header needed.** The URL is all a player needs: **send no
  `Authorization` header** to a player URL. A player can't add one
  anyway. A bearer on an allowlisted stream route also works without a
  token, but the URL is the contract.
- **6 hours.** The token is for that profile and that file, and runs
  out after 6 hours. Then the URL is a **401** `media access denied`:
  ask the detail or the manifest again for a fresh one. A manifest says
  when, in `urls_expire_at`.
- **Revoked with the device.** A URL minted under a device token stops
  when the token is revoked (§3.4): 401 `this device was signed out`.
- **Revoked by an admin stop.** When an admin stops the listening
  session, every URL already minted for it is a 401
  `this stream was stopped`. A new detail mints working ones.
- **Range.** Originals and AAC copies are served with HTTP Range
  (`206 Partial Content`, `Accept-Ranges: bytes`), so playback seeks
  and downloads resume.
- **`ETag`.** It names the file as it is now: its size and the time it was
  last written. Send it back to go on with the same file. With `If-Range` a
  changed file comes whole (`200`), with `If-Match` it is a `412`. With
  `If-None-Match` a file you hold already is a `304`.

**The stream routes:**

| Route | Serves |
|---|---|
| `GET /stream/{file_id}?token=` | a book track's original file, with Range |
| `GET /audiobooks/{id}/tracks/{index}/stream?token=` | the same file, addressed by book and track index (authorised the same way) |
| `GET /stream/{file_id}/aac.m4a?token=` | a book track's AAC copy (§5.5) |
| `GET /podcast-episodes/{id}/stream?token=` | a **downloaded** episode's file, with Range. An episode not downloaded is a **302** to the publisher's enclosure (`Cache-Control: no-store`, `Referrer-Policy: no-referrer`), or a 404 when the feed gives no usable address |
| `GET /podcast-episodes/{id}/aac.m4a?token=` | a downloaded episode's AAC copy. Not downloaded: 404 |

The original's URL has no file extension, and its `Content-Type` is the
file's own (`audio/mpeg`, `audio/ogg`, `audio/flac`, `audio/wav`,
`audio/mp4`, …). The copy's URL ends in `.m4a`. See §10 for why that
matters on Apple devices.

### 5.3 A book's detail

```http
GET /api/v1/audiobooks/7c1e…?client=ios
Authorization: Bearer <redacted>
```

```json
200
{
  "id": "7c1e…", "library_id": "f6d3…", "title": "Dune", "duration_ms": 35014,
  "track_count": 2, "chapter_count": 2, "available": true,
  "progress": {"position_ms": 0, "duration_ms": null, "finished": false, "…": "…"},
  "…": "…",
  "tracks": [
    {"index": 0, "file_id": "8f46…", "title": "01 - Part 1", "start_ms": 0,
     "duration_ms": 20007, "container": "ogg", "codec": "opus",
     "content_type": "audio/mp4", "size_bytes": 202605,
     "stream_url": "/api/v1/stream/8f46…/aac.m4a?token=<redacted>",
     "plan": {"action": "Transcode", "reason": "CodecUnsupported",
              "mode": "transcode", "delivery": "aac", "client": "ios"}},
    {"index": 1, "file_id": "63ad…", "start_ms": 20007, "…": "…"}
  ],
  "chapters": [
    {"index": 0, "title": "01 - Part 1", "start_ms": 0, "end_ms": 20007},
    {"index": 1, "title": "02 - Part 2", "start_ms": 20007, "end_ms": 35014}
  ]
}
```

The same track for `?client=firetv` plays as it is:

```json
{"index": 0, "file_id": "8f46…", "container": "ogg", "codec": "opus",
 "content_type": "audio/ogg", "size_bytes": 202605,
 "stream_url": "/api/v1/stream/8f46…?token=<redacted>",
 "plan": {"action": "DirectPlay", "reason": "Direct", "mode": "direct_play",
          "delivery": "file", "client": "androidtv"}, "…": "…"}
```

- **What the track fields describe.**
  - `content_type` is what `stream_url` serves.
  - `container`, `codec` and `size_bytes` are always the **source's**:
    a converted track's `size_bytes` is the original's, not the copy's.
    The copy's size is in the manifest (§7.2; CL6 reading 4).
- **Book-global times.** `start_ms` is the track's place in the book,
  and chapters are book-global too. A position of 25 000 ms in this book
  is 4 993 ms into track 1.
- **No name.** Without `?client=`, every `plan` is `null` and every
  `stream_url` is the original.

### 5.4 `plan`

| Field | Values |
|---|---|
| `action` | `DirectPlay` · `Remux` (the source's AAC copied into MP4 untouched) · `Transcode` (converted to AAC) |
| `reason` | `Direct` · `ContainerUnsupported` (the codec plays, or is AAC, but not in this container) · `CodecUnsupported` (the profile plays this codec nowhere) |
| `mode` | `direct_play` · `copy` · `transcode`: `action` in the words Now Playing uses |
| `delivery` | `file` (the original) · `aac` (the AAC copy) |
| `client` | the canonical profile name (`firetv` reads `androidtv`) |

**Where `plan` appears:**
- on book tracks (§5.3);
- on episodes, from `GET /podcast-episodes/{id}`, show pages and
  playlist entries. It is `null` for an episode that isn't downloaded:
  its `delivery` is `enclosure`, and there is no file to decide on.
- on manifest files (§7.2).

`codec` and `container` beside it are always the source's.

**An episode** carries `delivery` (`file`, `aac` or `enclosure`) and a
nullable `content_type` of its own, beside `plan`:

```json
GET /api/v1/podcast-episodes/e3b9…?client=ios
200
{"id": "e3b9…", "podcast_id": "c41f…", "library_id": "0d8b…", "show_title": "Calm Show",
 "title": "Episode 12", "length_ms": 3541880, "downloaded": true,
 "size_bytes": 56670208, "container": "mp3", "codec": "mp3",
 "stream_url": "/api/v1/podcast-episodes/e3b9…/stream?token=<redacted>",
 "delivery": "file", "content_type": "audio/mpeg",
 "plan": {"action": "DirectPlay", "reason": "Direct", "mode": "direct_play",
          "delivery": "file", "client": "ios"},
 "progress": {"position_ms": 0, "…": "…"}, "…": "…"}
```

For an episode not downloaded on the server:
- `"downloaded": false`, `"delivery": "enclosure"`, `"plan": null`;
- `content_type` is the type the feed announces, or `null`;
- `stream_url` redirects to the publisher.

### 5.5 The profiles

What each profile does with a source. *Direct* plays the file; *copy*
puts its AAC into MP4 untouched (`Remux`); *AAC* converts it
(`Transcode`).

| Source (container / codec) | `web` | Android (`android`, `androidtv`, `firetv`) | Apple (`ios`, `tvos`) |
|---|---|---|---|
| MP4 (`.m4a`/`.m4b`) / AAC | direct | direct | direct |
| MP3 / MP3 | direct | direct | direct |
| WAV / 16- or 8-bit PCM | direct | direct | direct |
| MP4 / ALAC | AAC | AAC | direct |
| FLAC / FLAC | AAC | **AAC** (CL5 correction) | direct |
| Ogg / Opus, Vorbis | AAC | direct | AAC |
| Ogg / FLAC | AAC | **AAC** (CL5 correction) | AAC |
| ADTS (`.aac`) / AAC | copy | copy | copy |
| ASF (`.wma`) / WMA | AAC | AAC | AAC |
| MP3, FLAC, Opus or Vorbis inside MP4 | AAC | AAC | AAC |
| AC-3 / E-AC-3 | AAC | AAC | AAC |
| 24-bit or float WAV | AAC | AAC | AAC |

**The rule** (code: `parlour_playback::AudioProfile`, `decide_audio`):
- **Which pairs are in.** A profile lists container + codec **pairs**.
  A pair is in only when a source says it plays on **every OS version
  the profile covers**. Anything uncertain converts: a needless
  conversion costs a short wait, while a wrong "direct" costs a book
  that doesn't play.
- **Which action.**
  - A listed pair is direct.
  - AAC in any other container is a copy.
  - Anything else converts.
- **No codec found** by the scan's probe plays as it is, since there is
  nothing to convert from.

**The floors:**
- **Android** covers **Android 5.0 (API 21)** and later. Every Fire OS
  meets that (Fire OS 5 is API 22).
- **Apple's** floor isn't stated: no Apple page read gives OS versions
  for these formats (§10).

**FLAC on Android (the CL5 correction).** Media3's FLAC support needs a
platform FLAC decoder, which is required only from API 27. Fire OS 5
and 6 are API 22 and 25. So FLAC, in `.flac` or in Ogg, converts for
every Android name.
- *If the owner vetoes:* the app's floor goes to API 27, or the app
  bundles Media3's FLAC extension, and FLAC moves back to direct.
- **Opus** stays direct: its decoder dates from API 21.

**`firetv` is an alias**, not a profile of its own. Amazon's pages give
no codec rows that would make a Fire TV play differently from another
Android 5.0+ device.

### 5.6 The AAC fallback

When a plan's `delivery` is `aac`, the URL is the source's **AAC
copy**:
- `/api/v1/stream/{file_id}/aac.m4a?token=…` for a book track;
- `/api/v1/podcast-episodes/{id}/aac.m4a?token=…` for an episode.

**What it is.**
- **AAC-LC in MP4**, with its index at the front (`+faststart`), so a
  player seeks by byte range from the first request.
- **Bit rate.** A book track gets 64 kb/s per channel: mono stays mono,
  more than two channels are folded to stereo. An episode's copy is
  128 kb/s. A source that is already AAC is copied untouched.
- **Content.** Pictures, tags and embedded chapters are dropped.
  Chapters and covers come from the catalog.
- **Kept.** It is made once and kept until the source changes.

**Waiting for it.**

```http
GET /api/v1/stream/63ad…/aac.m4a?token=<redacted>

503 Service Unavailable
Retry-After: 2
Content-Type: text/plain; charset=utf-8

converting to AAC
```

- Retry after `Retry-After` seconds. `HEAD` works for polling.
- Once the copy is made, the answer is `200`, or `206` for a Range
  request, with `Content-Type: audio/mp4`.
- The first wait is about **40 s per hour of audio** (measured on oryx
  in AB10). After that it starts at once.
- The book detail starts the copy of the track you'll resume in, and
  the episode route starts its copy, so the wait often overlaps opening
  the player.
- Ask for the next track's copy before it is needed.

**If the conversion fails** (ffmpeg can't read the source), the copy
URL answers **500** with code **`conversion_failed`**, the same word the
manifest uses:

```http
GET /api/v1/stream/63ad…/aac.m4a?token=<redacted>

500 Internal Server Error
Content-Type: application/json

{"error": {"code": "conversion_failed", "message": "this file could not be converted to AAC"}}
```

So an app needn't infer it from a bare 500. Any other 500 is something
else. (Before 2026-12-02 this was 500 `internal_error`; CL6 reading 5,
fixed in the review/fix loop.) The copy is tried again when the source
changes or the server restarts.

---

## 6. Listening sessions (AB8, CL3)

A listening session is one listen: Now Playing, the Activity feed, the
history and the stats are built from sessions. **A session never moves
the book's position.** Progress is written separately (§8.1).

### 6.1 While playing online: three reports

| Call | Body | Answer |
|---|---|---|
| `POST /api/v1/playback/start` | `item_id` (a book) **or** `episode_id`; `position_ms`, `duration_ms`; `client_name`, `client_version`, `device_name` (display only) | `200 {"session_id": "75e4…"}` |
| `POST /api/v1/playback/progress` | the same target, `session_id`, `position_ms`, and `listened_ms` since the previous report (pauses excluded) | `200 {"session_id": "…"}`. This may be a **new** id if the old session was closed meanwhile (an hour's silence, a restart); use it from then on. **409** if an admin stopped the session |
| `POST /api/v1/playback/stopped` | the same, at the position where it stopped | `204` |

```http
POST /api/v1/playback/start
Authorization: Bearer <redacted>
Content-Type: application/json

{"item_id": "7c1e…", "position_ms": 1000, "duration_ms": 35014,
 "client_name": "Parlour iOS", "client_version": "0.1", "device_name": "Phone"}
```

**The rules:**
- **One open session** per profile per book or episode. A new start
  closes the old one.
- **Now Playing** shows a session while it reports at least every 90 s.
- **An hour's silence** closes the session at its last report
  (`end_reason: "timeout"`).
- **Listening time** is capped by the clock.
- **Errors:**
  - sending both `item_id` and `episode_id`, or neither, is a 400;
  - a book or episode out of reach is a 404;
  - after an admin stop, `progress` is a 409:
    `this listening session was stopped by an administrator`. Stop
    playing and say so.

A session started with a token:
- is the token's profile's, labelled with the app's names;
- writes one `playback.listened` Activity line when it closes;
- is in the history, the stats and the sync feed.

### 6.2 Recorded offline: the upload

See §7.4.

### 6.3 History and stats

- `GET /api/v1/listening/sessions?before=&limit=` answers
  `{sessions: [...], next_before}`, newest first by `started_at`.
  - `limit` defaults to 50; 1–200.
  - Pass `next_before` as `before` for the next page; it is `null` on
    the last page.
  - Each session carries what the sync entry does, plus `title`,
    `authors`, `has_cover`, `show_title`, `artwork_url`, `profile_name`
    and `live`.
- `GET /api/v1/listening/stats?tz=` answers the `stats` object of §4.1.
  - A session counts on the day it started, in `tz`; an unknown zone is
    a 400.
  - `books` are by listening time; episodes count in the totals and
    days, and per show in `shows`.

---

## 7. Offline (CL4, CL5)

### 7.1 What offline means here

The app downloads a book's tracks or an episode's file, plays them
locally, and later pushes:
- **progress** (`POST /sync/progress`), under the newer-client-time
  rule;
- **sessions** (`POST /listening/sessions`), which never write
  progress;
- **bookmarks** (the ordinary bookmark routes, safe to retry).

### 7.2 Download manifests

```http
GET /api/v1/audiobooks/{id}/download?client=ios
GET /api/v1/podcast-episodes/{id}/download?client=ios
Authorization: Bearer <redacted>
```

A two-track Ogg/Opus book for an iPhone, once its copies are made:

```json
200
{
  "kind": "book", "id": "2620…", "library_id": "f6d3…", "podcast_id": null,
  "title": "Dune", "duration_ms": 35014,
  "downloadable": true, "reason": null,
  "version": "…(64 hex)",
  "total_bytes": 311270,
  "files": [
    {"file_id": "8f46…", "index": 0, "role": "track", "name": "01 - Part 1.m4a",
     "start_ms": 0, "duration_ms": 20007, "size_bytes": 171213,
     "sha256": "…(64 hex)", "content_type": "audio/mp4",
     "container": "ogg", "codec": "opus", "delivery": "aac",
     "plan": {"action": "Transcode", "reason": "CodecUnsupported",
              "mode": "transcode", "delivery": "aac", "client": "ios"},
     "url": "/api/v1/stream/8f46…/aac.m4a?token=<redacted>"},
    {"file_id": "63ad…", "index": 1, "role": "track", "name": "02 - Part 2.m4a",
     "start_ms": 20007, "duration_ms": 15007, "size_bytes": 140057, "…": "…"}
  ],
  "chapters": [
    {"index": 0, "title": "01 - Part 1", "start_ms": 0, "end_ms": 20007},
    {"index": 1, "title": "02 - Part 2", "start_ms": 20007, "end_ms": 35014}
  ],
  "urls_expire_at": "2026-11-30T20:39:11.346050027Z"
}
```

The same book with no `?client=` lists the originals:

```json
{"file_id": "8f46…", "index": 0, "role": "track", "name": "01 - Part 1.ogg",
 "size_bytes": 202605, "sha256": "…(64 hex)", "content_type": "audio/ogg",
 "container": "ogg", "codec": "opus", "delivery": "file", "plan": null,
 "url": "/api/v1/stream/8f46…?token=<redacted>", "…": "…"}
```

**An episode's manifest** differs from a book's in four ways:
- `"kind": "episode"` and its `podcast_id`;
- one file, with `"role": "enclosure"`, whose `file_id` is the episode's
  own id;
- `url` is `/api/v1/podcast-episodes/{id}/stream?token=…`, or its
  `aac.m4a`;
- `"chapters": []`. An episode's chapters come from
  `GET /podcast-episodes/{id}/chapters`.

| Field | |
|---|---|
| `files` | In play order |
| `file_id` | The id the URL serves: a track's media file, or the episode |
| `name` | The file's own name, with no folder. A copy's name has `.m4a` for its extension. No server path is ever in a manifest |
| `start_ms` | Book-global, as in the detail |
| `size_bytes`, `sha256` | What `url` serves, byte for byte: the original's, or the **copy's** when `delivery` is `aac`. SHA-256 of the whole file, lowercase hex |
| `content_type` | The original's type, or `audio/mp4` for a copy |
| `container`, `codec` | Always the source's |
| `delivery` | `file` or `aac`. It is **always present**: `file` when no `?client=` was sent (CL6 reading 1) |
| `plan` | The decision for the named profile (§5.4). `null` without `?client=` |
| `url` | Fetch with Range; a download can resume, with the answer's `ETag` (§5.2). It carries a 6-hour stream token, needs no header, and stops when the device token is revoked |
| `version` | A hash over the kind, the id, and every file's id, size and SHA-256 in order. It changes when any file is added, removed, reordered, changed or re-made, and it differs between profiles that get different files. `null` when not downloadable |
| `total_bytes` | The sum of `size_bytes` |
| `urls_expire_at` | When the URLs' tokens run out. After that, ask again |

**An album's manifest** (`GET /music/albums/{id}/download?client=&plays=`, D149)
has `"kind": "album"` and one file for each song, the one `/music/tracks` would
stream to that player. `item_id` is the song's id, `start_ms` is always 0, and
`"chapters": []`.

**When there is nothing to fetch now:** `downloadable: false`, `files`
empty, `version: null`, `total_bytes: 0`, and a `reason`:

| `reason` | Meaning | The app |
|---|---|---|
| `unavailable` | The book is unavailable, or the book or album has no track the scan found | keeps what it has, asks later |
| `not_downloaded` | The episode isn't on the server. It plays through the redirect to its publisher, which has no size or hash | has the server download it (below), or streams it |
| `downloading` | The server is downloading the episode | asks again after a few seconds |
| `changing` | A file on disk no longer matches the catalog (another size, gone, unreadable) until the next scan | asks later |
| `converting` | With `?client=`: AAC copies are still being made | asks again after a few seconds, as for the stream's 503 |
| `conversion_failed` | With `?client=`: a copy can't be made | gives up on this book for this profile; streaming its copy is a 500 with the same code, `conversion_failed` (§5.6) |

**An episode the server only streams (D140).**
`POST /podcast-episodes/{id}/download` has the server download it, and
answers 202, also when it has the episode or is already getting it. Then ask
for the manifest until it is `downloadable`. `not_downloaded` again means the
publisher didn't deliver it. A 409 means an admin turned this off for the
account. `can_download` on `GET /podcast-episodes/{id}` says whether to offer
the download at all.

**Copies are made two at a time.** For one manifest, at most two of its
copies are in the making at once. Each request starts the next ones, so
a fifty-track Ogg book for an iPhone needs the app to keep asking until
`downloadable: true`.

**What the app does with it:**
- **Download.** Fetch each file, check the bytes against `sha256`, and
  keep `version` with the copy.
- **A hash mismatch.** Fetch the file again. A second mismatch means it
  changed meanwhile: ask for the manifest again and start over.
- **Is my copy current?** When online, ask the manifest of what you
  hold, with the same `?client=`. Another `version` means stale. Fetch
  only the files whose `sha256` you don't have, and drop those no longer
  listed.
  - An episode's change also shows in the sync feed (`size_bytes`,
    `downloaded`, `updated_at`).
  - A book's doesn't, so the manifest is the check.
- **404** (`no such book` / `no such episode`). The book or episode is
  gone, or out of reach: a grant taken away, or an explicit show with
  D41 off. The answer doesn't say which. Remove the copy.

**Cost.** The first manifest of a file reads it once to hash it, at most
two files at a time server-wide. After that a manifest is one `stat` per
file.

### 7.3 Replaying offline progress

The app keeps its latest state of each book or episode it played
offline, with the time it made that state. Back online, it sends them
all:

```http
POST /api/v1/sync/progress
Authorization: Bearer <redacted>
Content-Type: application/json

{
  "progress": [
    {"item_id": "5d0c…", "position_ms": 1000000,
     "client_updated_at": "2026-11-23T08:10:00Z"},
    {"item_id": "0f4a…", "position_ms": 2400000, "finished": true,
     "client_updated_at": "2026-11-29T21:00:00Z"},
    {"episode_id": "e3b9…", "position_ms": 600000, "hidden": true,
     "client_updated_at": "2026-11-29T21:30:00Z"}
  ]
}
```

| Field | |
|---|---|
| `item_id` / `episode_id` | The book, film or episode of a show, or the podcast episode: exactly one |
| `file_id` | Optional, for a film or an episode of a show: the file the place is in, which says which edition (D160). One that isn't the title's is ignored |
| `position_ms` | **Required.** Where the app was, book-global for a book. Not negative; clamped onto the book or episode |
| `finished` | Optional. Without it, the library's finish rule decides from the position |
| `hidden` | Optional: hidden from Continue Listening. Without it, a moved position clears the flag and an unmoved one keeps it |
| `client_updated_at` | **Required.** When the app made this state, by its own clock. It is what the rule compares. One that is ahead of the server's clock counts as now (D179) |

**A film or an episode of a show (D142)** follows the same rule, against the
time its position was last set. `finished` is "watched": 90% of the length sets
it, and `false` never clears it. `hidden` is ignored.

**The answer** has one result per record, in the order sent:

```json
200
{
  "results": [
    {"item_id": "5d0c…", "episode_id": null, "status": "stale",
     "reason": null, "error": null,
     "progress": {"position_ms": 3000000, "duration_ms": 3600000, "finished": false,
                  "finished_at": null, "last_listened_at": "2026-11-30T10:00:00Z",
                  "updated_at": "2026-11-30T10:00:00.4Z", "hidden": false,
                  "client_updated_at": "2026-11-30T10:00:00Z"}},
    {"item_id": "0f4a…", "episode_id": null, "status": "applied",
     "reason": null, "error": null,
     "progress": {"position_ms": 2400000, "finished": true, "…": "…"}},
    {"item_id": null, "episode_id": "e3b9…", "status": "rejected",
     "reason": "not_found", "error": "no such book, video or episode", "progress": null}
  ]
}
```

**The rule: the newer client time wins.**
- **Applied or not.** A record is applied only when its
  `client_updated_at` is **strictly later** than the stored progress's
  time: its `client_updated_at`, or `updated_at` for a row older than
  AB11.
- **Positions are never compared.** A newer deliberate rewind applies;
  an older record further ahead does not.
- **The record is whole.** `finished` and `hidden` win or lose with
  their record's time:
  - an old `finished: true` doesn't finish a book another device
    un-finished later;
  - a newer `finished: false` on a finished book keeps the app's
    position (it is the app's state, not an un-finish by hand).
- **Cleared progress stays cleared.** If the progress was cleared at or
  after the record's time, the record is `stale`, with
  `progress: null`. Cleared before it, the record is a new start.

| `status` | Meaning | `progress` |
|---|---|---|
| `applied` | Newer than what was stored; written | what is stored now |
| `unchanged` | Already stored as sent (a retry); nothing written | what is stored |
| `stale` | What is stored is newer, or the progress was cleared after this record; nothing written | the newer progress, which the app takes as its own; `null` when cleared |
| `rejected` | Not taken; `reason` is `invalid`, `too_old` or `not_found` | `null` |

**Any status takes the record out of the outbox.** A rejected one would
only be refused again.

**The limits:**
- **Age.** A record more than **90 days** old by `client_updated_at` is
  `too_old`: CL2's tombstone window, which the cleared-progress rule
  needs.
- **Clock.** A record from a clock that runs fast counts as made when it
  arrives. With its own time it would win every later comparison. Times
  are cut to the microsecond before they are compared, so a retry in
  nanoseconds still matches.
- **Batch.** **1–100 records** per call, each book or episode once: the
  app sends its latest state, not a history.
- **Reach.** A book or episode gone, without a grant, explicit with D41
  off, a video item, or the wrong kind is `not_found`, judged at replay
  time. Send it again once it is in reach.

**Errors for the whole call** (nothing is applied):
- 400 `send 1 to 100 progress records`;
- 400 for the same book or episode twice;
- 422 for a record that doesn't parse (a missing `position_ms` or
  `client_updated_at`, a time that isn't RFC 3339). This one is plain
  text (§1);
- 401 for a revoked token;
- a network error or 5xx: send the same batch again. Records already
  applied come back `unchanged`.

**How it differs from the online write** (`PUT …/progress`, §8.1):

| | `PUT …/progress` (online) | `POST /sync/progress` (replay) |
|---|---|---|
| Conflict rule | last arrival wins | newer client time wins |
| `client_updated_at` | optional (the server's time when absent or ahead) | required |
| `position_ms` | optional | required |
| `finished: false` on a finished book | un-finishing by hand: the position goes to 0 | the app's state: the position stays as sent |
| `last_listened_at`, `finished_at` | the server's time | the app's `client_updated_at` |
| `updated_at` | the server's time | the server's time, so the sync feed carries it |
| Shape | one book or episode per call | 1–100 records, one result each |

Applied records are in every device's next sync, the replaying one's
included. A replay writes no session, no Activity line and no play
count.

### 7.4 Uploading sessions recorded offline

Each offline listen goes into an outbox under a **UUID the app makes
once**, kept until the upload succeeds.

```http
POST /api/v1/listening/sessions
Authorization: Bearer <redacted>
Content-Type: application/json

{
  "sessions": [
    {"id": "7d3c9a2e-…", "item_id": "5d0c…",
     "started_at": "2026-11-26T03:30:00Z", "ended_at": "2026-11-26T04:00:00Z",
     "start_position_ms": 60000, "position_ms": 1860000, "duration_ms": 61200000,
     "listened_ms": 1700000,
     "client_name": "Parlour iOS", "client_version": "0.1", "device_name": "Phone"},
    {"id": "a01f44c0-…", "episode_id": "e3b9…",
     "started_at": "2026-11-27T12:00:00Z", "ended_at": "2026-11-27T12:20:00Z",
     "start_position_ms": 0, "position_ms": 1200000, "listened_ms": 1200000}
  ]
}
```

| Field | |
|---|---|
| `id` | **Required.** The app's UUID for this session. Not the nil UUID |
| `item_id` / `episode_id` | Exactly one |
| `started_at`, `ended_at` | **Required.** The app's clock, RFC 3339. `ended_at` is not before `started_at`. When it is ahead of the server's clock, the session ended now, and both move back by the same time (D179) |
| `start_position_ms`, `position_ms` | **Required**, not negative. Where it started and ended, book-global |
| `duration_ms` | Optional: the book's or episode's length as the app knows it |
| `listened_ms` | Optional: listening time, pauses excluded. Without it, how far the position moved forward. Either way it is capped at `ended_at − started_at` |
| `client_name`, `client_version`, `device_name` | Optional, display only |

```json
200
{"results": [
  {"id": "7d3c9a2e-…", "status": "created", "reason": null, "error": null},
  {"id": "a01f44c0-…", "status": "rejected", "reason": "not_found",
   "error": "no such book or episode"}
]}
```

| `status` | Meaning |
|---|---|
| `created` | Stored for the first time |
| `updated` | Uploaded before and different now. Stored again: last arrival wins |
| `unchanged` | Uploaded before, identically. Nothing written (a retry) |
| `rejected` | Not stored. `reason`: `invalid` (fields don't make a session, a negative position, the nil id), `too_old` (started more than 90 days ago), `not_found` (gone or out of reach), `conflict` (the id is taken by another session: another profile's, a live one, or one on another book) |

**Any status takes the session out of the outbox.**

**Errors for the whole call** (nothing is stored):
- 400 for an empty batch, more than 100 sessions, or an id twice;
- 422 for a session that doesn't parse (JSON `unprocessable` since 2026-12-02, §1);
- 401 for a revoked token.

On a network error or 5xx, resend the batch: the ids make it safe.

**What an uploaded session is:**
- a closed session (`end_reason: "stopped"`) with the app's times, and
  `uploaded_at` set to the server's time;
- one `playback.listened` Activity line, at first upload;
- counted in the stats on the day it started by the app's clock;
- in every device's next sync.

It **writes no progress**, is never in Now Playing, and never closes a
live session.

A listen that began online and went offline midway is **two** sessions:
the live part, which times out at its last report, and the offline rest
under a new id. Each counts only its own listening time.

---

## 8. Progress, bookmarks, playlists, collections (D35)

### 8.1 Progress (online)

- `GET /api/v1/audiobooks/{id}/progress` and
  `GET /api/v1/podcast-episodes/{id}/progress` answer the progress
  object.
- `PUT` the same path with any of `position_ms`, `finished`, `hidden`
  and `client_updated_at`. At least one of the first three is needed.
- `DELETE` clears it (`204`), which leaves a tombstone in the sync feed.

```http
PUT /api/v1/audiobooks/7c1e…/progress
Authorization: Bearer <redacted>
Content-Type: application/json

{"position_ms": 1860000, "client_updated_at": "2026-11-30T14:39:21Z"}
```

```json
200
{"position_ms": 1860000, "duration_ms": 61200000, "finished": false,
 "finished_at": null, "last_listened_at": "2026-11-30T14:39:22.01Z",
 "updated_at": "2026-11-30T14:39:22.01Z", "hidden": false,
 "client_updated_at": "2026-11-30T14:39:21Z"}
```

**How a write is applied:**
- **Last arrival wins.** The online write compares nothing.
- **Times.** `client_updated_at` is stored as sent, or the server's time
  when it is absent or ahead of that. `updated_at` is always the server's.
- **The position** is clamped onto the book.
- **Finishing.** A position at the library's finishing point finishes
  the book. `finished: false` on a finished book puts the position back
  to 0 (an un-finish by hand).
- **Hiding.** Any change clears `hidden`, unless `hidden` is sent.

**When to use which.** Write online with `PUT` while playing: every
10–30 s and on pause or stop are reasonable. Progress made **offline**
goes through the replay (§7.3), never through `PUT`, or an old write
could rewind newer progress.

`GET /api/v1/audiobooks/progress?since=` is AB4's older per-resource
progress feed. A native app uses the sync call instead.

### 8.2 Bookmarks (books only)

| Call | Answer |
|---|---|
| `GET /api/v1/audiobooks/{id}/bookmarks` | this profile's bookmarks in the book, by time |
| `POST /api/v1/audiobooks/{id}/bookmarks` `{position_ms, title?}` | `201` with the new bookmark, or `200` with the existing one when the book already has a bookmark at that time (retitled if a title is sent) |
| `PATCH /api/v1/audiobooks/{id}/bookmarks/{bookmark}` `{title}` | renamed; the time stays |
| `DELETE /api/v1/audiobooks/{id}/bookmarks/{bookmark}` | `204`. Again: `404 no such bookmark`, which the app reads as done |

A bookmark is `{id, item_id, position_ms, title, created_at,
updated_at}`.

**Offline bookmarks** go through these same routes when the app is
back, and are safe to retry. Bookmarks carry no client time, so there
is no conflict rule: one another device deleted comes back if an
offline device adds it again.

### 8.3 Playlists and collections

**Playlists** are the profile's own, one library each (books,
episodes or songs, never mixed). One of films and shows' episodes belongs to
none: its `library_id` and `library_name` are null, and its `library_kind` is
`videos` (D189).
- `GET /api/v1/playlists?library_id=` lists them. Each library of films or
  shows lists all of those.
- `POST /api/v1/playlists` `{library_id, name, description?}` makes one
  (`201`), of films and episodes when the library is of either.
- `GET /api/v1/playlists/{id}?client=&plays=` gives the entries in order. A
  book entry carries `book` (the list's shape, no tracks). An episode
  entry carries `episode`, decided for the profile. A song's `kind` is
  `track`, and it carries `track` as `GET /music/tracks` does. A film's or a
  show's episode's is `video`, and `video` has its place and length.
- `PATCH /api/v1/playlists/{id}` `{name?, description?}` changes it;
  `DELETE` removes it.
- `POST /api/v1/playlists/{id}/items` `{item_id}` (a book, a song, a film or
  a show's episode) or `{episode_id}` (a podcast's) appends an entry (`201`; a
  duplicate is a 409). `{album_id}`, or a season or a show as `{item_id}`,
  appends what it holds and isn't in it yet, and is a 409 when all of it is.
- `PUT /api/v1/playlists/{id}/items` `{items: [entry ids]}` sets the new
  order, naming every visible entry (a mismatch is a 409).
- `DELETE /api/v1/playlists/{id}/items/{entry}` removes one, answering
  `{…, "playlist_deleted": bool}`. Removing the last entry deletes the
  playlist, as Audiobookshelf does.

**Collections** are per library, shared by every profile with a grant,
and **read only** to a token:
- `GET /api/v1/collections?library_id=`;
- `GET /api/v1/collections/{id}`.

Admins edit them on the web.

**Both are in the sync feed** (§4) by id; the details above add the
covers and progress.

### 8.4 What stays on the device (D35)

These never sync through the server, and there is no route for them:
- the **Up Next queue** (POD8's synced queue became playlists);
- **playback speed**, per book or per show;
- the **sleep timer**;
- **skip intervals**;
- Smart Speed / Voice Boost-style processing, if an app ever has it.

---

## 9. Errors

| Status | When | Body |
|---|---|---|
| 400 `bad_request` | An unknown `?client=`; a garbage sync cursor; an unknown `tz`; a batch that can't be taken; `select a profile first` (a web session with no profile; never a token) | JSON |
| 400 `bad_request` / 415 `unsupported_media_type` / 422 `unprocessable` | A body that isn't JSON (400), has no JSON content type (415), or has a missing or mistyped field (422). The whole call is refused. The `message` is the framework's sentence | JSON (plain text before 2026-12-02) |
| 401 `unauthorized` | `not signed in` (no credential); `device token not recognised` (revoked, malformed, a disabled user, a non-Bearer header); `device tokens aren't accepted here` (a route off the allowlist); `media access denied` (a stream URL with an expired or missing token); `this device was signed out` (a stream URL minted under a revoked token); `this stream was stopped` (an admin stop) | JSON |
| 404 `not_found` | Gone, **or out of the profile's reach**: no grant, or an explicit show or episode with D41 off. The two are never told apart. On the sign-in, `no such profile` | JSON |
| 412 `other_profile` | The request named a profile, and the token is on another one (§3.3) | JSON |
| 409 `conflict` | A live progress report after an admin stop; a playlist duplicate or a reorder that doesn't name every entry | JSON |
| 429 `rate_limited` | Sign-in backoff; the message gives the seconds left | JSON |
| 500 `conversion_failed` | An AAC copy that can't be made (§5.6) | JSON |
| 500 `internal_error` | Anything else that went wrong on the server | JSON |
| 503 | An AAC copy still being made: `Retry-After: 2` | plain text |

**D41 in practice.** With the profile's explicit flag off, an explicit
show and everything in it act as if they don't exist:
- the show and episode routes, manifests and streams are 404;
- they are absent from lists and the sync feed;
- replays and uploads for them come back `not_found`.

Turning the flag on brings them back, and the next sync is a
`scope_changed` reset.

---

## 10. What the apps' first device tests must check

No device was in hand when the profiles were set (CL5 readings 1–2;
CL6 reading 8).
The server's table stands until a device says otherwise. A failure
found on a device is a one-line move from direct to AAC plus a unit
test, made on the server, not worked around in the app.

**The Android app (Phase 3), on the household Fire OS version and a
phone:**
- **FLAC fails without the extension below API 27,** in Ogg and in
  `.flac`. That confirms the CL5 correction. If the app's floor ends up
  at API 27, or it bundles Media3's FLAC extension, ask the owner to
  move FLAC back to direct.
- **Opus and Vorbis in Ogg** play and seek.
- **URLs without an extension play** when the response is `audio/ogg`,
  `audio/wav` or `audio/mpeg`.
- **Exact MP3 seeking.** ExoPlayer's seeking by the Xing header in a VBR
  MP3 is often imprecise. A book resumed in a VBR MP3 can land seconds
  off unless the app enables `FLAG_ENABLE_INDEX_SEEKING` (which scans
  the file). The app should set it for books.
- **ADTS.** The server never serves raw ADTS to any profile; it is
  copied into MP4. The app needn't handle it.

**The iOS app (Phase 6), on an iPhone, and on an Apple TV for
`tvos`:**
- **`.flac` files** play and seek in AVPlayer. Apple's pages list FLAC
  with no container and no OS version.
- **`.wav` files** (16- and 8-bit PCM) play.
- **`.m4b` books, and AAC / ALAC in `.m4a`,** play as MP4 audio.
- **URLs without an extension.** The original's URL
  (`/api/v1/stream/{id}?token=…`) has none; the server sends
  `audio/flac`, `audio/wav`, `audio/mpeg` or `audio/mp4`. If AVPlayer
  won't pick a parser from the `Content-Type`, there are two fixes:
  - the app sets the type on its asset, which needs no server change;
  - or the server adds an extension to the URL path, which is a
    **contract change** to this page.

  The copy's URL already ends in `.m4a`.
- **Ogg, Opus and Vorbis really don't play** in AVPlayer. If they do,
  they could move to direct.

**What the walkthrough (§2) needs a device for.** Signing in, syncing,
replaying and uploading are fully settled by the server. They were
checked on 2026-11-30 under a device token against a private instance,
and the flows cover them. Only step 4, downloading files the device
really plays, leans on the checks above (CL6 reading 7). The iOS app has
done all of steps 4 to 6 and 8 since 2026-12-24 (D135), in the simulator.
