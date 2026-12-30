# Audiobooks, podcasts and audio clients — plan (2026-11-23)

The owner's three new tracks, in his words (2026-11-23):

1. **Native audiobooks** — build an Audiobookshelf-style audiobook
   feature *into* Parlour as a first-class citizen (its own library,
   metadata and per-user listening progress), instead of Parlour
   leaning on Audiobookshelf-compat as its audiobook story. Keep the
   ABS-compat endpoints working.
2. **Podcasts** — the Parlour server manages RSS feeds in its
   interface, the *server* fetches new episodes, and clients (iOS
   app, Fire Stick, tablet, web) sync subscriptions and playback
   progress from the server.
3. **Client direction (API design only for now)** — the future iOS
   app's audiobook experience is modelled on the Audiobookshelf
   client the owner uses today; its podcast experience on Overcast.

These are Phases 10–12 in `ROADMAP.md`; the task checklists are in
`TODO.md`. Open product questions are DECISION NEEDED entries
**D26–D35** in `DECISIONS.md`. They are the owner's calls, and
nothing here answers them. Where the first phase must build
*something* before an answer (AB1–AB5 are built in the first
Phase 10 PR), this doc says what it builds, why that is the easiest
choice to reverse, and what changing it would cost.

**2026-11-24 — D26–D35 decided** (`DECISIONS.md`). In short:
**no ABS-compat bridge** — Parlour builds its own audiobook server
and its **own web and mobile clients**, and the owner stays on
Audiobookshelf (with the Audiobooth app) until they ship (D26); so
point 1's "keep the ABS-compat endpoints working" no longer applies.
**No ABS progress import** (D27, AB9 cancelled). Everything else
**mirrors what Audiobookshelf does** where ABS has an equivalent
(D28–D35), and anything without one is **deferred until the owner
asks**. The sections below are updated to match; where AB1–AB5
differ from ABS, see "Follow-up from D28–D35". The client UI,
derived from the owner's Audiobooth and Overcast screenshots, is
`UI-AUDIO-REFERENCE.md`.

**Clean-room rule, extended.** Audiobookshelf is GPL-3.0 and
Overcast is proprietary. The AGENTS.md rule for Emby, Jellyfin and
Silo applies to both: matching their behaviour and information
architecture is fine, but their code, assets, icons and wording are
not. Parlour stays MIT.

---

## Where things stand (read before planning)

- **There are no ABS-compat endpoints in Parlour today.** The only
  Audiobookshelf work on the books was Phase 5's X2 ("ABS surface so
  ABS apps work before Parlour grows native audiobook support"),
  which was never started. "Keep the ABS-compat endpoints working"
  therefore costs nothing now. Whether X2 is ever built, and for how
  long it lives, is **D26**. *2026-11-24: D26 — never built; X2 is
  cancelled.*
- The schema already allows `audiobooks` and `podcasts` library
  kinds, and the admin UI already offers them. Before Phase 10, an
  audiobooks library scanned **nothing**: the walker only knows
  video extensions.
- ARCHITECTURE §7 and §10 already settle the direction: libraries
  are typed but share **one catalog** (`media_items` +
  `media_files` + `media_streams`), and "every new library type is a
  `catalog` + `metadata` addition, not a new server". Phase 10
  follows that and does not add a second catalog.
- Watch state is per **profile** (ARCHITECTURE §2: "watch_state is
  per profile + item"). The owner wrote "per-user listening
  progress". Phase 10 stores progress per profile, like video, so
  each household member under one login keeps their own place.
  D29 asks whether that is what he meant. *2026-11-24: D29 — yes;
  ABS's per-user progress maps onto Parlour's profiles.*

---

## Phase 10 — Native audiobooks

### What a book is on disk (AB2, built 2026-11-23)

The scanner follows the folder layouts audiobook tools and
downloaders already produce (`Author/Title/…`,
`Author/Series/Title/…`), so the owner's existing library should
scan without renaming:

- Audio files: `m4b m4a mp3 flac ogg oga opus aac wav wma`.
- **Every folder that directly holds audio files is one book.**
  Its tracks are those files.
- **Disc folders fold into their parent.** A folder named like
  `CD 1`, `Disc 2`, `Disk3` or `Part 01` (nothing else in the name)
  belongs to the book in the folder above, and its files come after
  the earlier discs' files. *AB11: only `CD` / `Disc` / `Disk`,
  optional whitespace and 1–3 digits, as ABS reads them; `Part 01` is
  a folder of its own ("Aligning with Audiobookshelf (AB11)").*
- An audio file sitting directly in the library root is a book on
  its own (typical for single-file `.m4b` books).
- Track order: tag disc number, then the disc folder's number, then
  tag track number, then natural file-name order (`Chapter 2`
  before `Chapter 10`). The order is stored as
  `media_files.track_index`.
- A book's identity (`stable_key`) is its folder path relative to
  the library root. Re-scans are idempotent. A book whose folder was
  renamed or moved is known by its files, and keeps everyone's place
  and bookmarks (D171).

### Metadata from tags (AB2, built)

ffprobe reads every track's format tags and the chapters. The first
track that has a tag wins:

*AB6 (2026-11-26) changed two things in this table:*
- tags now come from the **first track** only, as ABS reads them;
- tags are one source in a per-library precedence list, and the
  folder name is its own source.

Embedded cover art is now extracted too. See "Metadata sources,
matching and covers (AB6)" below.

| Field | Source, first that's present |
|---|---|
| title | `album`; for a single-file book, `title`; else the folder or file name |
| authors | `album_artist`, else `artist`; else the top-level folder when the book sits in one (`Author/Title`, `Author/Series/Title`). *AB11: the nearest author folder instead* |
| narrators | `composer` (the usual audiobook convention; plenty of files leave it empty) |
| year | first four digits of `date` / `year` |
| overview | `description`, else `comment` |
| genres | `genre`, split on `;` / `,` / `/` |
| cover | `cover.jpg` / `folder.jpg` (or `.png`) in the book folder, served from the media path; since AB6, embedded cover art when there is no such image |

Several authors or narrators in one tag (`A, B`, `A & B`, `A; B`)
are split. They are stored as `people` linked through `item_people`
with roles `author` / `narrator`. That is the same table cast uses,
so the author page (AB7, built) is a query, not a migration.

### Chapters (AB2, built)

- A track with embedded chapters (m4b/m4a, some mp3s) contributes
  them, shifted onto the book's timeline by the track's start
  offset.
- A track without chapters becomes one chapter, titled with its
  `title` tag or its file name.
- Chapters live in `book_chapters (item_id, chapter_index, start_ms,
  end_ms, title)`, rebuilt whenever a book's tracks change.

### Progress (AB4, built — D29 decided 2026-11-24; follow-ups below)

- Stored in `book_progress (profile_id, item_id, position_ms,
  duration_ms, finished, finished_at, last_listened_at,
  updated_at)`. That is its own table, not `user_data`, so nothing
  in Phase 1–9 behaviour changes (Continue Watching, unwatched
  filters, the Emby importer and the export draft). D29 asks
  whether it should be folded into `user_data` instead. Switching is
  one migration.
  *POD1 (2026-11-26): the same table also holds podcast-episode
  progress (D29). A row has `item_id` (a book) or `episode_id` (an
  episode), never both; the primary key became `UNIQUE (profile_id,
  item_id)`. Book queries are unchanged ("Schema (POD1)").*
- `position_ms` is **book-global**: milliseconds from the start of
  track 0. Clients map it to (track, offset) with the track list's
  `start_ms` values. One number per book is what makes cross-device
  sync simple.
- **Finished is explicit:** a client sets `finished: true` (the web
  player does it when the last track ends). There is deliberately
  no percentage rule: when to auto-finish is part of D29.
  *AB11: ABS's rule — the library's auto-finish threshold (10 s, or a
  percentage), un-finishing by hand resets the position to 0, plus
  the hide flag ("Aligning with Audiobookshelf (AB11)").*
- Writes are **last-write-wins** in arrival order, as video
  reporting is today. The rule for offline clients is part of D33.
  *AB11: the client's own timestamp is stored too
  (`client_updated_at`); last arrival still wins.*

### Native API (AB3/AB4, built)

All under `/api/v1`, cookie session, scoped to the **active
profile's** library access (no access reads as 404, like items).

| Method + path | What |
|---|---|
| `GET /audiobooks?library_id=&q=&sort=title\|added\|recent` | Books the profile can reach, with authors, narrators, duration, track and chapter counts, cover flag, and this profile's progress inline |
| `GET /audiobooks/{id}?client=` | One book: the above plus `tracks` (index, file id, title, `start_ms`, `duration_ms`, codec, size, a tokenised `stream_url`) and `chapters`. *AB10:* with `client` (a profile name) each track has a `plan`, and a track that profile can't play has the AAC fallback as its `stream_url` |
| `GET /stream/{file_id}/aac.m4a` | *AB10:* a book track as AAC in MP4, with Range; 503 + `Retry-After` until it is made; same token as the file |
| `GET /audiobooks/{id}/tracks/{index}/stream` | Track audio with HTTP Range (single range, 206/416), authorised by stream token or session, the same rules as `/stream/{file_id}` |
| `GET /audiobooks/{id}/progress` | This profile's progress (zeros when never started) |
| `PUT /audiobooks/{id}/progress` | `{position_ms?, finished?, hidden?, client_updated_at?}` (the last two AB11); position is clamped to the book's length; returns the stored row |
| `DELETE /audiobooks/{id}/progress` | Back to "not started" |
| `GET /audiobooks/progress?since=<rfc3339>` | Every progress row for this profile changed after `since`: the bulk pull a client does on launch |

`stream_url` points at the existing `/api/v1/stream/{file_id}`
with a 6-hour HMAC token. AVPlayer, ExoPlayer and `<audio>` can play
it without sending cookies.

### Web (AB5, built)

An audiobooks library's page lists books (cover, title, authors,
progress). `/book/[id]` plays the book in an `<audio>` element,
track after track, with a chapter list. It resumes from the stored
position and writes progress every 15 s, on pause, on a seek, and
when the page closes, but only once the page has actually played. It marks the book finished when the last track ends.
Items of kind `audiobook` anywhere else (Home rails, search) link to
`/book/[id]`.

### Metadata sources, matching and covers (AB6, built 2026-11-26)

Built to **D30** (mirror Audiobookshelf's metadata handling). ABS
behaviour was read from its docs and server source (behaviour only,
nothing copied). Code: `crates/catalog/src/book_meta.rs` (the pure
readers and the merge), `crates/catalog/src/book_sync.rs` (the
database half: the sidecar slot, applying a match, writing beside a
book, covers), `crates/metadata/src/books.rs` (the two providers),
`crates/server/src/book_match.rs` (the admin API),
`web/src/lib/BookMatch.svelte`. Migration
`20261129000000_book_metadata.sql`.

**Local sources, merged in a per-library order.** Each audiobooks
library has an ordered precedence list
(`libraries.metadata_precedence`). A book's sources are read and
laid over each other in that order, and a later source overwrites
what an earlier one gave, field by field. The default is ABS's order,
with Parlour's own sidecar as the last word:

| id | source | what it gives |
|---|---|---|
| `folder` | the book folder's name, and the top-level folder above it (*AB11: the nearest author folder, and the title folder's name parsed*) | title (a root file's name without its extension); authors, split ABS's way (below); *AB11: subtitle, narrators, year, ASIN and the series sequence from the title folder* |
| `tags` | the audio tags of the **first track** in disc/track order | title (`album`; for a single-file book also `title`), `subtitle`, authors (`album_artist`, else `artist`), narrators (`composer`), year (`date`, else `year`), `publisher`, `isbn`, `asin`, `language`, overview (`description`, else `comment`), genres (`genre`) |
| `nfo` | an `.nfo` in the book folder, ABS's `Key: value` style | `Title` (`Title: Subtitle` splits), `Author`, `Narrator` / `Read by`, `Genre`, `Publisher`, `ASIN`, `ISBN`, `Language`, the year from the date and copyright lines, and `Book Description` to the end of the file. An XML (Kodi-style) `.nfo` says nothing here |
| `txt` | `desc.txt` and `reader.txt` | the whole of `desc.txt` as the overview; the first line of `reader.txt` as the narrators |
| `opf` | an `.opf` package document (Calibre and others) | the Dublin Core title, creators (authors, and narrators by role), date, publisher, description, subjects, language, ISBN / ASIN identifiers |
| `abs_json` | ABS's own `metadata.json`, read as an input | `title`, `subtitle`, `authors`, `narrators`, `genres`, `publishedYear` (else `publishedDate`), `publisher`, `description`, `isbn`, `asin`, `language`; anything else in the file is not read |
| `sidecar` | Parlour's `book.parlour.json` (D14), or the server's copy of it that a match left (below) | every field it carries, authoritatively |

- **How a field merges.** A source that has a field replaces it; a
  source that doesn't says nothing. Lists (authors, narrators,
  genres) are replaced whole, never merged. An empty list replaces
  only from the sidecar, where a present `[]` means "none" (§13.2 of
  `IMPORT-EXPORT.md`); from any other source it says nothing.
- **The title is never empty.** When no source gave one, the
  folder's (or file's) name is used.
- **A source left out of the list isn't read.** The admin edits the
  list per library (Server → Library → "Audiobook metadata sources":
  reorder, turn sources off). `GET | PUT
  /api/v1/admin/libraries/{id}/metadata-precedence` with
  `{"sources": [...]}`; the list needs at least one source, each a
  known id, none twice. An audiobooks library only.
- **Which files are a book's.** A folder book reads the files in its
  own folder (not its disc folders): the first `.nfo` and the first
  `.opf` by name, `desc.txt`, `reader.txt`, `metadata.json`,
  `book.parlour.json`, matched without regard to case. A book that is
  one file in a library root reads only `<stem>.parlour.json` beside
  it, because everything else in a root is shared.
- **Fields the shared item row has no column for** (`subtitle`,
  `publisher`, `isbn`, `asin`, `language`, the provider ids a match
  recorded) live in `book_metadata`, and `GET /api/v1/audiobooks/{id}`
  returns them, plus `match` (`provider`, `provider_id`, `mode`,
  `matched_at`; `null` when unmatched).
- **A re-scan stays idempotent.** `book_metadata` keeps a fingerprint
  of the book's metadata files (path, size, mtime), the precedence
  and the merge rules' version. An unchanged book with an unchanged
  fingerprint is skipped unprobed, as in AB2; a changed source file
  or a changed precedence list re-merges it. A book with no metadata
  files and no match merges to what AB2 gave it, apart from the
  first-track and author-splitting alignments listed below.

**Author splitting.** Folder names split ABS's way (follow-up item
5): on `;`, `&` and the word `and`, then on commas, where comma parts
that all lack a space are read as `Last, First` pairs (`Sanderson,
Brandon` → Brandon Sanderson) and a single-word surname before given
names is turned round (`Tolkien, J. R. R.`). Tags, NFO and
`reader.txt` keep AB2's tag splitting (`;`, `&`, ` / `, commas only
when every part has a space).

**Covers.** A book has one poster, in this order:

1. a cover an admin's match applied (in the artwork cache, variant
   `match`), while its file is there;
2. the folder's `cover.*` / `folder.*` image (variant `file`, served
   from the media path, as AB2 built);
3. **embedded cover art** from the first track in play order that
   carries a picture, extracted into the artwork cache as
   `poster-embedded.jpg` (`.png` for a PNG), variant `embedded`. Only
   when the book is probed; an earlier extraction is kept until then.

Cover bytes are sniffed (JPEG, PNG or WebP only), never trusted by
their name, and written atomically.

**Manual match (admins).** ABS matches by hand, and so does Parlour:

- `GET /api/v1/admin/audiobooks/{id}/match/search?provider=&title=&author=`
  searches one provider (`google`, the default, or `openlibrary`);
  title and author default to the book's own. Results keep the
  provider's order, each with a title `confidence` (0–1) for display.
- `POST /api/v1/admin/audiobooks/{id}/match` with `{"provider",
  "provider_id", "mode", "cover"}` applies one result. **The admin
  chooses `mode`** (D30): `overwrite` (every value the provider has
  replaces the book's) or `fill_gaps` (it fills only what the book
  lacks). The API has no default for it. `cover` (default true) takes
  the provider's cover: always with `overwrite`, and with `fill_gaps`
  only when the book has none.
- `DELETE /api/v1/admin/audiobooks/{id}/match` forgets the match.
  The server's copy and the matched cover go, and the next scan merges
  the book from its local sources again. Files written beside the
  book stay, because Parlour never deletes beside the media.
- In the web UI: a **Match** panel on `/book/[id]` for admins
  (provider, title, author, results with covers; "fill gaps" is
  preselected, "overwrite" one click away; "use the cover").

**Library-wide quick match.** `POST /api/v1/admin/libraries/{id}/metadata`
on an audiobooks library (the "Quick match" button on its card)
queues a job. For every available book it searches **Google Books** by
title and first author, takes the first result whose title is at
least 0.5 similar to the book's (also against "title subtitle"),
and **fills gaps only**, covers included (only where a book has
none). One book's failure goes on the job and the rest carry on. The
job waits 1 s between books, to stay inside the anonymous quota.
*ABS's default, checked 2026-11-26 in its server source:* its quick
match, both per book and library-wide, fills only empty fields and
sets a cover only where there is none, unless a server-wide "prefer
matched metadata" setting is on, and that setting is **off by
default**. The library-wide match passes no override, so it follows
that setting. D30's open question is answered by that, so quick match
is fill-gaps.

**Providers.**

- **Google Books** (D30: ABS's default for books): the public volumes
  API. **A key is optional.** Matching works without one on Google's
  anonymous quota. With `PARLOUR_GOOGLE_BOOKS_API_KEY` set in the
  server's environment (passed through by `docker-compose.yml`), it is
  sent in Google's `X-Goog-Api-Key` header, never in a URL, and
  provider errors are stripped of their URL, so the key can't reach a
  job error, an API error or a log. No key appears in the repo, its
  fixtures or its tests: the flow test makes one up at run time.
- **Open Library:** `search.json` and its covers service. No key.
  Requests carry Parlour's User-Agent
  (`Parlour/<version> (+https://github.com/nuniesmith/parlour)`, no
  contact address), as Open Library asks of applications.
- **Audnexus: left out.** It was checked on 2026-11-26, as asked
  on 2026-11-23. Its code is GPL-3.0, but neither its README nor its
  API reference publishes any terms of use for the public instance.
  Its data is assembled from Audible's API and product pages, and the
  project states no permission to redistribute it. That doesn't
  clearly permit a third-party server to depend on it, so Parlour
  doesn't. The search API answers 400 for `provider=audnexus`.
  Audible itself, and covers-only sources, are not built either:
  D30 names Google Books and Open Library first.

**Where a match is kept.** D30: in the server's own metadata area by
default, beside the book only under the per-library opt-in.

- **The server's copy.** A match leaves `book_sidecars`: a
  `parlour-sidecar` document (kind `audiobook`) holding everything the
  book then holds, with the provider, id and mode. It fills the
  merge's `sidecar` slot, so a re-scan keeps the match, as ABS keeps
  a match in the `metadata.json` it saves in its own metadata folder.
- **Which wins in the slot.** The book's own `book.parlour.json`
  wins when there is no server copy, or when the file has changed
  since the match. Otherwise the server copy wins: an admin's match
  beats the file until the file changes, as §13.6 of
  `IMPORT-EXPORT.md` has it for video.
- **Beside the book** only where the library has `write_sidecars` on
  (XFER5's flag, reused, now accepted for audiobooks libraries; no
  second flag). A match then writes `book.parlour.json` into the
  book's folder, and a matched cover as `cover.jpg` beside it. D14's
  sidecar rules hold:
  - the writes are atomic;
  - only into a folder that belongs to this book alone: never a
    library root (so a single-file root book never gets one), never
    a folder with another book's available audio under it;
  - `cover.jpg` is written only for a JPEG, never over a file
    Parlour didn't write, and never when the folder already has its
    own cover image under another name.

  Parlour writes **no `.nfo`** beside a book, because ABS's book NFO
  is a different format and is read only. The file formats are in
  §13.15 of `IMPORT-EXPORT.md`.

**Tests.** Unit: the precedence lists, the field-by-field merge,
folder author splitting, first-track tags, each local reader against
fixtures (`crates/catalog/tests/fixtures/books/`), overwrite vs fill
gaps, the sidecar slot, cover sniffing, quick match's pick, and both
providers' JSON against recorded responses
(`crates/metadata/tests/fixtures/books/`). Flow:
`crates/server/tests/book_match_flow.rs` scans a library of
ffmpeg-made books against a stub Google Books and Open Library (no
network, no key). It covers:

- the merged sources and embedded covers;
- search, fill-gaps and overwrite;
- the precedence API;
- writing beside books under the opt-in;
- quick match, and forgetting a match;
- a re-scan after each step, which must change nothing;
- a configured key travelling only in the header, never in a URL
  or an error.

#### Readings made in AB6 — for the owner's veto

Each is a reading inside D30, not a new decision.

1. **Quick match always fills gaps**, as ABS's does by default. There
   is no equivalent of ABS's server-wide "prefer matched metadata"
   switch. To overwrite, an admin matches the book by hand.
2. **Quick match uses Google Books only** (ABS's default provider
   for a book library). Open Library is offered per book.
3. **Quick match visits every available book.** ABS has per-library
   options to skip books that already have an ASIN or ISBN; their
   defaults weren't confirmed, and they aren't built.
4. **Quick match's bar is a title similarity of 0.5**; below it a
   book is counted as "no match" and left alone.
5. **The per-book API has no default mode.** The admin must send
   `overwrite` or `fill_gaps`. The web panel preselects fill gaps,
   the non-destructive choice.
6. **A matched cover beats the folder's image** when the admin chose
   overwrite with the cover; with fill gaps it applies only to a book
   with no poster. This follows ABS, where an override cover replaces
   the book's.
7. **Embedded cover: the first track in play order that has a
   picture**, not strictly the first track. Tags come strictly from
   the first track (D30).
8. **The `folder` source keeps AB2's author folder (the top level)**
   and reads the title folder's name raw. Nearest-folder authors and
   title-folder parsing (ASIN, narrator, sequence, year, subtitle)
   are AB11 (follow-up items 3–4), and the series folder is AB7
   (*built: it is part of the `folder` source, "Series and authors
   (AB7)"*). *AB11 built both: "Aligning with Audiobookshelf
   (AB11)".*
9. **Tag author splitting stays as AB2 has it** (follow-up item 5
   asked for this to be reviewed here); only folder names split ABS's
   way. The precedence work didn't need a change.
10. **A source left out of the precedence list is not read at all**,
    and the admin may leave out or move `sidecar` too. An imported
    library starts with the default order (see D40 below).
11. **Matches and precedence changes are not in the Activity feed.**
    A video fix-match isn't either; XFER5's audit covers only the
    write-beside-media flag, which these reuse.
12. **Forgetting a match leaves files written beside the book**,
    because Parlour never deletes beside the media; delete them by
    hand to drop them.

**D40 — decided 2026-12-02 (`docs/DECISIONS.md`), option (b).** A
book's match (`book_sidecars`) and an audiobooks library's precedence
list travel in the export bundle, which is now **format version 2**
(built in the review/fix loop; `docs/IMPORT-EXPORT.md` §3, §5.4–§5.5,
§13.15). The match travels without its file fingerprint, so a
`book.parlour.json` found beside the book on the new host wins over
it. A version-1 bundle has neither: from one, a match survives only as
a `book.parlour.json` written beside the book under the opt-in.
*Originally (AB6): "Open: D40 (DECISION NEEDED) … Today neither does
(format v1 is unchanged)."* **D36 (the audio tables) is still open:**
AB6 doesn't touch `book_progress` / `book_chapters`, and the bundle
doesn't gain them.

### Series and authors (AB7, built 2026-11-26)

Built to **D28** (mirror Audiobookshelf's catalog model: series are
their own records joined to books with a sequence on the link, so a
book can sit in several series; authors are records linked to books).
ABS behaviour was read from its server source on 2026-11-26
(behaviour only, nothing copied). Code: `crates/catalog/src/book_meta.rs`
(`folder_series`, `tag_series`, the `series` field of the merge),
`crates/catalog/src/book_sync.rs` (`write_series`,
`remove_empty_series`), `crates/server/src/series.rs` (the API),
`web/src/lib/BookShelf.svelte` / `BookGrid.svelte`,
`web/src/routes/series/[id]`, `web/src/routes/author/[id]`. Migration
`20261130000000_series.sql`.

**What's stored.**

- `series (id, library_id, name, sort_name, created_at)`: one per
  library and name, the name compared without regard to case;
  `sort_name` drops a leading article, as items' `sort_title` does.
- `book_series (item_id, series_id, sequence, sort_order)`: a book's
  place in a series. `sequence` is text as the source gave it (`1`,
  `2.5`, `1a`), NULL when there was none; `sort_order` is the series'
  position in the book's own list. The primary key is
  `(item_id, series_id)`, so a book sits in a series once.
- **Authors need no table.** They are the `people` linked through
  `item_people` with role `author` (AB1, AB6's merge), so an author
  page is a query.

**Where a book's series come from.** A series is a book-level fact
like the others AB6 merges: the merge gained a `series` list, and two
of the existing sources give it. There is **no new source** in the
precedence list, and nothing AB6 already merged changed.

| source | series it gives |
|---|---|
| `folder` | the **series folder**: the folder right above the title folder, only when two or more folders sit above the title (`Author/Series/Title`), as D28 has it. `Author/Title` and a file in the library root have none. Only the three folders nearest the book count, so `Genre/Author/Series/Title` gives `Series`. No sequence (reading 2); *AB11: the sequence the title folder's name gives* |
| `tags` | from the **first track** (D30), ABS's tag names: the name from `series`, else `show`, else `mvnm` (MP4's movement name); the sequence from `series-part`, else `episode_id`, else `mvin`, else `part`. When the name and the sequence both hold the same number (more than one) of `;`-separated parts, they pair up into several series; otherwise it is one series with both values taken whole. Only when there is no name tag: `grouping` (else `grp1`), split on `;`, each part `Name #sequence` (the sequence is the one word after the last ` #`) or just `Name` |

- **Merge.** A list, like authors: a later source that names any
  series replaces the book's list whole; one that names none says
  nothing. With the default order, a book's series tags therefore
  replace its series folder. A source left out of a library's
  precedence list isn't read, so its series aren't either.
- **Clean-up.** Names and sequences are trimmed; a blank name is
  dropped; a name repeated in one book's list (without regard to
  case) is kept once, the first time.

**A re-scan stays idempotent.** A book's series links are rebuilt with
its other merged fields, whenever AB6 re-merges it (new, changed or
missing tracks, a changed metadata file, a changed precedence list):
its links are deleted and written again from the merge, each series
found by library and name or created. A re-scan therefore never
duplicates a series or a link, and a book that isn't merged again
keeps its links. The merge rules' version went to `ab7.1`, so the
first scan after this change merges every book once (and probes it,
as AB6's own first scan did) to fill in its series. At the end of
every scan of a library, a series no book links to any more is
removed. A book whose files went missing keeps its links, as it keeps
its progress, and is shown unavailable on its series page.

**API.** All under `/api/v1`, cookie session, scoped to the active
profile's library access. A series or author the profile can't reach
reads as 404.

| Method + path | What |
|---|---|
| `GET /series?library_id=&q=` | Series the profile can reach, by `sort_name`: `id`, `library_id`, `name`, `sort_name`, `book_count`, `finished_count` (this profile's finished books in it), `cover_book_id` (the first book in sequence order that has a cover) |
| `GET /series/{id}` | The above plus `books`: the book list's shape (AB3) in **sequence order** |
| `GET /authors?library_id=&q=` | People credited as author on an audiobook the profile can reach, by name: `id` (the person), `name`, `book_count` |
| `GET /authors/{id}?library_id=` | The above plus `books` (by title) and `series` (the series those books sit in, each with how many of the author's books it holds) |

The book list and detail (`GET /audiobooks`, `GET /audiobooks/{id}`)
gained `series` (`id`, `name`, `sequence`, in the book's own order)
and `author_refs` (`id`, `name`, in the order of `authors`), and the
book list's `q` now matches series names too.

**Sequence order** is ABS's: the sequence read as a number (its
leading number, so `1a` reads as 1; text with no leading number reads
as 0, as ABS's cast does), books with no sequence last, then by title.

**Web.** An audiobooks library's page has three views, **Books**,
**Series** and **Authors** (`?view=series`, `?view=authors`), each with
a search. A series tile shows a cover, the book count and how many
this profile has finished; `/series/[id]` lists the series' books in
sequence order, each marked "Book N", with links to its authors.
`/author/[id]` lists the author's series and books. On `/book/[id]`
the authors link to their pages, and each series reads "Book N of
Series", linked.

**Tests.** Unit (`book_meta`): the series folder, ABS's series tags
(fallbacks, pairing, `grouping`), `Name #sequence` parsing, a later
source replacing the list. Flow: `crates/server/tests/series_flow.rs`
scans a library of ffmpeg-made books. It covers series from the folder
and from tags, a name differing only in case, one book in two series,
sequence order, the author pages, search, library access, a missing
book, a precedence change, empty series removed, and re-scans that
duplicate nothing.

#### Readings made in AB7 — for the owner's veto

Each is a reading inside D28 (and D30's merge), not a new decision.

1. **Series ride in the existing `folder` and `tags` sources.** They
   don't get a precedence entry of their own, and a later source's
   series replace an earlier one's whole, as ABS does and as AB6
   merges authors.
2. **A folder series has no sequence yet.** ABS reads the sequence from
   the title folder's name (`Book 2 - Title`, `Vol 1 -`, `1.`) when
   there is a series folder. That is title-folder parsing, AB11's
   follow-up item 3. Until then, a book whose series is known only
   from its folder has no sequence, so it comes after the sequenced
   books, by title. *AB11 built it: a folder series takes the sequence
   the title folder's name gives.*
3. **Only the folder and the tags give series.** ABS also reads them
   from an OPF (`calibre:series`) and from its `metadata.json`.
   Parlour reads neither yet (a follow-up, if wanted). Parlour's
   sidecar format (§13.15 of `IMPORT-EXPORT.md`) has no series, so a
   sidecar says nothing about them. Neither match provider gives
   series either, so a match leaves them as they are.
4. **One series per library and name, without regard to case.** It is
   spelt as its first book by folder has it. ABS's unique index is on
   the exact name. Case-only variants as two series seemed the worse
   reading.
5. **A book's links are rebuilt whole from its sources.** ABS edits
   them in place and keeps a book's series when its sources go silent,
   because ABS lets a user edit series by hand. Parlour has no series
   editing, so the sources are the whole truth, and the links are
   rebuilt the way AB6 rebuilds a book's other merged fields.
6. **Empty series go at the end of every scan.** ABS removes series
   that lost their last book in a scan. A missing book keeps its
   links, so a series of only missing books stays, its books shown
   unavailable.
7. **Sequence order follows ABS's numeric cast**, including text with
   no leading number reading as 0 (so a `Prequel` sorts first). Books
   with no sequence come last, then ties go by title.
8. **Authors are not per library.** ABS's authors are. Parlour's
   `people` are shared across libraries (and with video cast), so an
   author page spans every audiobooks library the profile can reach,
   unless `?library_id=` narrows it (the library's Authors view
   passes it). Lists sort by name as stored (first name first). ABS's
   default author sort wasn't confirmed, and there is no last-first
   sort. There are no author photos or bios: ABS takes those from
   Audnexus, which AB6 left out.
9. **Narrators stay `people` rows with role `narrator`** (follow-up
   item 7, decided here as asked). ABS keeps a plain list of names on
   the book, and nothing a listener sees differs. Keeping the rows
   avoids a migration that would move data for no behaviour. Search
   by narrator already works, a narrator filter would be a query, and
   the export bundle already carries them through `item_people`. So
   the decision implies no change. No narrator browse view is built:
   it isn't in AB7's scope.
10. **`series` and `book_series` stay out of the export bundle**
    (`coverage.rs`: left out). They are rebuilt by the new host's scan
    from the same folders and tags, like `book_metadata`, so format v1
    is unchanged. If series ever come from a match or a hand edit, it
    becomes the same question as D40.
11. **The book list's search matches series names too**, as ABS's
    search finds series.
12. **The first scan after this change probes every book once**
    (merge rules `ab7.1`), as AB6's did. On a large library that scan
    is slow once, then unchanged books are skipped again.

### Aligning with Audiobookshelf (AB11, built 2026-11-26)

Built to **D28** (the catalog model and the on-disk rules), **D29**
(finishing, the hide flag) and **D33** (the client's timestamp): the
"Follow-up from D28–D35" items that were still open after AB6 and AB7,
items 1, 3, 4, 8, 9 and 10. ABS behaviour was read from its server
source on 2026-11-26 (`scandir.js`, `MediaProgress`, `Library`,
`User`, `PlaybackSessionManager`, `MeController`; behaviour only,
nothing copied). Code: `crates/catalog/src/audiobooks.rs`
(`disc_folder_number`), `crates/catalog/src/book_meta.rs`
(`parse_title_folder`, `folder_fields`), `crates/server/src/audiobooks.rs`
(`apply_write`, `reaches_finish`), `crates/server/src/book_settings.rs`
(the library settings), `web/src/routes/admin/library`,
`web/src/routes/book/[id]`. Migration
`20261201000000_ab11_align_abs.sql` (the timestamp only orders it after
AB7's; written 2026-11-26).

**Disc folders (item 1).** A folder folds into the book above it only
when its whole name is `CD`, `Disc` or `Disk` (any case), optional
whitespace, and 1–3 digits: `CD 1`, `cd1`, `Disc 02`, `DISK 123`.
`Part 1` is a folder of its own, as ABS reads it, and so are `Disc-1`,
`Disc_1` and `CD 1234`, which AB2 also folded. Such a folder holding
audio is now a book of its own (`Author/Book/Part 1` is the book
`Part 1`, in the series `Book`, by `Author`). A book's identity is its
folder (`stable_key`), so **a book AB2 built from `Part` (or
`Disc-1` / `Disc_1`) folders becomes one new book per folder** at the
next scan. The old book is marked missing, not deleted, and keeps its
progress, which the new books don't inherit.

**The title folder's name (item 3).** The `folder` source parses it in
ABS's order:

1. an **ASIN** in square brackets, exactly ten capital letters or
   digits, standing at the start, at the end or between spaces:
   `Title [B0015T963C]`;
2. a **narrator** in braces at the very end, after a space:
   `Title {Jim Dale}` (several split as folder authors are);
3. a **series sequence**, only when the book has a series folder: the
   name is split on ` - `, and the first part that reads as a sequence
   is taken out. A part reads as one when it is an optional `Vol `,
   `Vol. `, `Volume ` or `Book ` (any case), up to three digits with an
   optional decimal of one or two digits, an optional trailing dot, and
   then either nothing or a space and more text. More text counts only
   after a label or a trailing dot: `Book 2 - Title`, `1. Title`,
   `1 - Title`, `0.5 - Title`, `Vol. 3 Title` are sequences;
   `101 Dalmatians` and `1984` are titles;
4. a **publish year** at the very start: four digits, optionally in
   parentheses, then a hyphen: `1994 - Title`, `(1994) - Title`,
   `1994-Title`. `Title (2001)` and `2001 A Space Odyssey` keep their
   numbers;
5. a **subtitle** after the first ` - `, only when the library's
   **"parse subtitles"** setting is on (off by default):
   `Title - Subtitle`.

So `Vol 2 - 1999 - The Middle - A Subtitle {Ann Reader} [B000000002]`
in a series folder, with subtitles on, is the title `The Middle`,
subtitle `A Subtitle`, book 2 of the series, 1999, read by Ann Reader,
ASIN `B000000002`. When nothing is left for a title, the name is the
title untouched. The values join the `folder` source, so the later
sources in the precedence list (tags, NFO, …) replace them as they
replace any folder value. **A folder series now has its sequence**
(AB7 reading 2): it is the one the title folder gave.

**Which folders count (item 4).** Only the three folders nearest the
book: the title, then — with two or more folders above it — the series
right above and the author above that; with one folder above, that one
is the author. Folders higher up are ignored. AB2 took the *top-level*
folder as the author, so `Genre/Author/Series/Title` credited `Genre`;
it now credits `Author`. As in ABS, `Genre/Author/Title` still reads
`Genre` as the author and `Author` as the series: with three folders
the middle one is the series position (AB7 already read it so).

**Library settings.** An audiobooks library has three settings of its
own, ABS's, beside the metadata precedence (AB6): `GET | PUT
/api/v1/admin/libraries/{id}/audiobook-settings` with
`{"parse_subtitles", "finish_remaining_seconds", "finish_percent"}`
(all three on a PUT; an audiobooks library only; admins only), edited
on Server → Library → "Audiobook settings".

| setting | default | what |
|---|---|---|
| `parse_subtitles` | off | a title folder's ` - Subtitle` is its subtitle. Part of every book's sources fingerprint, so a change merges the library's books again at the next scan |
| `finish_remaining_seconds` | 10 | finished once less than this much of the book is left; 0 is off; at most a day |
| `finish_percent` | off (null) | finished once the position is past this share of the book (1–100); when set it **replaces** the time rule |

**Finishing (item 8).** On every progress write (`PUT
/audiobooks/{id}/progress`):

- a write **with a position**, on a book whose length is known, is
  checked against the library's rule: less than
  `finish_remaining_seconds` left (strictly less, so exactly 10 s left
  is not finished), or with `finish_percent` set, a position strictly
  past that share. Reaching it finishes an unfinished book
  (`finished_at` is set). A finished book moved back **before** the
  point is unfinished again, as ABS does; one whose position didn't
  move stays finished. A write without a position leaves `finished`
  alone, and a book of unknown length never finishes by itself;
- **finishing by hand** (`finished: true`) finishes the book and leaves
  the position where it is (or where the same write puts it);
- **un-finishing by hand** (`finished: false` on a finished book) puts
  the position back to **0**, as ABS does, and ignores a position sent
  with it. The web player follows: "Mark as not finished" starts the
  book over;
- a `finished` the client sends always wins over the rule, both ways.

**Hide from Continue Listening (item 9).** `book_progress.hidden`, per
profile and book. `PUT …/progress` with `{"hidden": true}` hides the
book, `{"hidden": false}` shows it again, and neither moves anything
else. The next write that **moves the position** clears it (unless
that write sends `hidden: true` itself); finishing alone doesn't, and
un-finishing by hand does, because it moves the position to 0. Every
progress shape (`progress` in the book list and detail, the single
GET/PUT, the bulk sync rows) carries `hidden`. AB8's Continue
Listening shelf reads it; there is no web control before that shelf.

**The client's timestamp (item 10).** A write may send
`client_updated_at` (RFC 3339): when the client made the update, by its
own clock. It is stored as sent, in `book_progress.client_updated_at`,
and returned everywhere progress is; a write without one stores the
server's time there. The **last write to arrive still wins**: nothing
compares times or positions (D33). `updated_at` stays the server's
time, so the bulk sync's `?since=` cursor can't miss a write from a
client whose clock is behind. A time that doesn't parse is refused
(4xx) and nothing is stored. The web player sends its time with every
write.

**The bundle.** Format v1 is unchanged. The three library settings
stay behind (`coverage.rs`: an imported library starts with ABS's
defaults), and `hidden` / `client_updated_at` are part of
`book_progress`, which stays the open proposal of §9 of
`IMPORT-EXPORT.md` (D36): not carried.

**A re-scan.** The merge rules' version is now `ab11.1`, so the first
scan after this change merges (and probes) every book once, then
unchanged books are skipped again.

**Tests.** Unit (`audiobooks`, `book_meta`): disc folders and
grouping, ABS's worked title-folder examples (ASIN, narrator,
sequences with and without a series folder, years, subtitles on and
off, `101 Dalmatians`, `1984`), the nearest folders in deep layouts,
the fingerprint with the subtitle setting. Unit (`server`): the
finishing point (strict comparisons, the percentage replacing the
time, unknown length), every progress rule above, and the hide flag.
Flow: `crates/server/tests/abs_alignment_flow.rs` scans ffmpeg-made
books with no tags: `Part` folders as books and `Disc` folders folded,
a parsed title folder in `Genre/Author/Series/Title`, a folder series
in sequence order, the settings API and its checks, subtitles turned
on (one re-merge, then nothing), auto-finish at exactly the threshold
and with a percentage, both hand rules, the hide flag through moves and
marks, the client's time stored and the sync cursor unaffected.
`audiobook_flow.rs` was updated where AB4's explicit-only rules
changed.

#### Readings made in AB11 — for the owner's veto

Each is a reading inside D28, D29 or D33, not a new decision.

1. **Disc folders are exactly ABS's**, not just "without `Part`":
   only whitespace may sit between the word and the digits, and only
   1–3 digits, so `Disc-1`, `Disc_1` and `CD 0001` stop folding too
   (D28 says "only"). Each such book moves identity, as a `Part`
   book does.
2. **A file in a library root keeps its name unparsed**, as AB2 had
   it. Only the title *folder* is parsed; whether ABS parses a root
   file's name the same way wasn't checked.
3. **"Parse subtitles" is a per-library setting.** ABS keeps it as one
   server-wide scanner setting; Parlour follows its own per-library
   settings pattern (the precedence list is per library too), with the
   same default, off. On a server with one audiobooks library the two
   read the same. (ABS's off default comes from D28; its settings file
   wasn't readable on 2026-11-26 to check it again.)
4. **What the title folder gives is part of the `folder` source**, so
   tags and the later sources replace it field by field, with the
   default order. An admin who wants the folder's ASIN or narrator to
   win moves `folder` later in the precedence list.
5. **When parsing leaves no title**, the name stays the title
   (`Book 3` in a series folder is the title `Book 3`, sequence 3). ABS
   on that edge wasn't checked.
6. **The rule runs on every progress write with a position.** ABS
   applies its library settings only when a playback session syncs (a
   plain progress update falls back to 10 s or to values the client
   sends), and doesn't check a brand-new progress record at all.
   Parlour has no listening sessions yet (CL3), so its one write path
   uses the library's settings, and a first write can finish a book.
7. **A `finished` the client sends wins over the rule.** In ABS, a
   hand finish sent together with a position before the point is
   undone by the same write; here it stands.
8. **A finished book moved back before the point is unfinished** (as
   ABS does), reversing AB4's "a new position does not un-finish". So
   re-listening a finished book un-finishes it on its first saved
   position. `finish_percent` 100 is accepted and, with ABS's strict
   comparison, never finishes a book.
9. **Hiding goes through `PUT …/progress`** (`hidden`), with no
   separate endpoint, and showing again is `hidden: false`. ABS hides
   by its progress record's id, so a book with no progress can't be
   hidden there; here hiding a never-started book stores a progress
   row at 0 with the flag.
10. **The client's time has its own column.** ABS overwrites its
    record's update time with the client's; Parlour keeps `updated_at`
    as the server's time (the sync cursor) and stores the client's in
    `client_updated_at`, on new rows too (ABS ignores it on a new
    record). Nothing checks it against the server's clock, as in ABS;
    an unparseable one is refused here, where ABS logs it and uses its
    own time. `last_listened_at` and `sort=recent` stay on the server's
    time.
11. **The new settings and columns stay out of the bundle** (format v1
    unchanged): library settings start at ABS's defaults on an imported
    library, and the `book_progress` columns follow the table's open
    proposal (D36).
12. **The first scan after this change probes every book once**
    (merge rules `ab11.1`), as AB6's and AB7's did.

### Listening sessions and Home shelves (AB8, built 2026-11-26)

Built to **D29** (a listen is a session, no play count; sessions feed
Now Playing and the Activity feed; per-profile stats; ABS's book
shelves with the per-item hide) and **D35** (sessions and stats are
kept by the server). ABS behaviour was read from its server source on
2026-11-26 (`libraryFilters.js`, `libraryItemsBookFilters.js`,
`LibraryController.js`; behaviour only, nothing copied). Screens follow
`UI-AUDIO-REFERENCE.md` §4.2–§4.4. Code: `crates/server/src/listening.rs`
(sessions, history, stats), `crates/server/src/shelves.rs` (the
shelves), the audiobook branch of the playback reports in
`crates/server/src/playback.rs`, `HOME_RAILS` in `profiles.rs`;
web `lib/AudioShelf.svelte`, `lib/BookShelf.svelte` (the library's Home
view), `lib/ListeningHistory.svelte`, `routes/+page.svelte`,
`routes/book/[id]`, `routes/settings/listening`, `lib/NowPlaying.svelte`.
Migration `20261202000000_ab8_listening_sessions.sql` (the timestamp
only orders it after AB11's; written 2026-11-26).

**Sessions, through the video machinery.** A book's listening session
goes through the same three reports video uses —
`POST /api/v1/playback/{start,progress,stopped}` with the book's id as
`item_id` and book-global positions — and sits in the same live
registry, so **Now Playing** (`GET /api/v1/admin/sessions`) lists it
beside the viewing sessions (`item_kind: "audiobook"`, no stream plan;
*AB10: a plan when the book page named its profile*)
and the admin **Stop** works on it. The video session shape carries
audio without breaking video; what it can't carry (listening time, a
record that outlives the process) is in the new `listening_sessions`
table, one row per session, per profile:

- **start** opens a session at the player's position. Any session the
  same profile still has open **on the same book** closes first
  (`replaced`). No `user_data` row is written and `play_count` is never
  touched (follow-up item 13), and there is no Activity line yet;
- **progress** moves the position and adds listening time: what the
  player says it listened since its previous report (`listened_ms`,
  pauses excluded), or, when it sends none, how far the position moved
  forward — either way never more than the wall-clock time since the
  previous report plus 5 s. A report whose session was closed meanwhile
  opens a fresh one and answers with its id (`{"session_id"}`), so the
  player carries on in the new one;
- **stopped** closes it where the player left it (`stopped`);
- a session silent for **an hour** is closed at its last report
  (`timeout`) by the server's 15-minute tick; an admin stop closes it
  at once (`admin`) and revokes the stream tokens of **every track** of
  the book, so the next track is refused too.

The book's position is still written by `PUT /audiobooks/{id}/progress`
(AB4/AB11, unchanged): the session is the record of a listen, the
progress row is where the book is. The web player sends both: a
session report every 15 s while the book page is open (paused or not,
as the video player does, so the session stays in Now Playing), on a
pause, when the book ends, and a `keepalive` stop when the page goes
away.

**Activity.** A closed session — stopped, replaced, timed out or
stopped by an admin — writes one `playback.listened` line, in the
Playback category: "jordan listened to *Book* for 18 min", with the
session id, times, start and end positions, listening time and how it
ended in `detail`. Opening a session writes nothing. An admin stop also
writes the usual `playback.stopped_by_admin` line.

**The profile's own sessions and stats.**

| Method + path | What |
|---|---|
| `GET /api/v1/listening/sessions?before=&limit=` | This profile's sessions, newest first, open ones included; `live` while the player is still reporting (90 s, the viewing sessions' rule). Paged by `started_at` (`next_before`) |
| `GET /api/v1/listening/stats?tz=` | Totals from the same sessions: all time, today, sessions, days listened, per day (newest first) and per book (most first). A session counts on the day it **started**, in the IANA time zone given (UTC by default; an unknown zone is a 400) |
| `GET /api/v1/admin/listening/sessions?profile_id=&before=&limit=` | Every profile's sessions, for admins |

The profile's views only show books it can still reach (A6); the
admin's list shows everything. The web: **Preferences → Listening**
(the profile's "Listening now", stats and history) and **Server →
Sessions** (a listening-sessions table under Now Playing).

**Home shelves.** `GET /api/v1/audiobooks/home?library_id=` returns
ABS's seven book shelves for the active profile, over every audiobooks
library it can reach or the one named, at most **10** each (ABS's
default), books in the book list's shape (progress inline), series and
authors in AB7's shapes:

| shelf | what qualifies (as ABS) | order |
|---|---|---|
| Continue Listening | a position past 0, not finished, **not hidden** | progress last updated, newest first |
| Continue Series | per series: at least one book finished, none in progress (not finished with a position past 0 — hidden or not), one still unfinished; the book shown is the **first unfinished** in sequence order | the series' most recent progress update, newest first |
| Recently Added | books added in the last **60 days** | newest first |
| Recent Series | series created in the last **60 days**, with at least one book | newest first |
| Discover | books not finished with no position, that stand alone or are the **first book** of a series the profile hasn't started | random each time |
| Listen Again | finished books | progress last updated, newest first |
| Newest Authors | authors whose first book here arrived in the last **60 days** | newest first |

**Where they show.** On **Home**, each shelf is a Home Screen rail
(`continue_listening`, `continue_series`, `recently_added_books`,
`recent_series`, `discover_books`, `listen_again`, `newest_authors`),
after the video rails by default, ordered and hidden per profile in
**Preferences → Home Screen** (UI7) — except **Continue Listening,
which can be moved but not hidden** (a hide is refused with a 400, and
a stored one is ignored). An audiobooks library's page now opens on a
**Home** view (before Books, Series, Authors) with the same shelves for
that library alone, in the same order. Empty shelves aren't drawn.

**The hide control.** A Continue Listening card shows the percent
listened and the time left, and a "⋯" menu: **Hide from Continue
listening** (`PUT …/progress {"hidden": true}`) and **Mark as finished**.
The book page of a hidden book says so and offers **Show it there
again** (`{"hidden": false}`); the next position move clears the flag
anyway (AB11). AB11's write rules are untouched.

**The bundle.** `listening_sessions` is *Proposed* in `coverage.rs`, not
carried: per-profile state like `book_progress`, so it follows D36's
open answer and a format change (`IMPORT-EXPORT.md` §8–§9). The
`playback.listened` Activity lines travel with the Activity feed (D25).
The new Home Screen rail ids travel inside the profile's existing rail
preferences, so format v1 is unchanged.

**Not here.** The native-client side is still CL3/CL6: device tokens
(CL1), sessions a client recorded offline and uploads later, and the
documented contract. *CL3 (2026-11-29) built the token side and the
offline upload ("Listening sessions (CL3)"); the contract is CL6's.* Bookmarks, playlists and collections (D35) are
CL2/POD work; per-user hidden series (ABS's "hide from Continue
Series") and the library settings `onlyShowLaterBooksInContinueSeries`
/ `hideSingleBookSeries` aren't built.

**Tests.** Unit: the listening-time cap, its phrase, the Home rails
(Continue Listening never hidden). Flow:
`crates/server/tests/listening_flow.rs` scans ffmpeg-made books and
drives the reports the web player sends — no `user_data` row, the
session in Now Playing and in the profile's list, the clock cap, the
stop into Activity (and a second stop adding nothing), a start
replacing an open session, an admin stop (409 to the player, the
track's token refused), an hour's silence closed and a fresh session
opened by the next report, stats in a time zone, paging, another
profile's empty view, the admin list — then every shelf's membership:
in progress / finished / hidden (and the hide clearing on a move),
Continue Series moving on through a series, Discover's series rule, the
60-day shelves, a library filter, a profile with nothing started and a
profile with no access, and the Home Screen rails.
`home_flow.rs` and `preferences_flow.rs` list the new rails. Checked in
headless Chromium against a private instance: the book page opens a
session on play, reports listening time, keeps it open through a pause
and closes it on leaving; the Activity line; Home's shelves; the hide
menu; "Show it there again"; the library's Home view; the Listening
page; Server → Sessions; the disabled Continue listening box.

#### Readings made in AB8 — for the owner's veto

Each is a reading inside D29, D35 or the UI reference, not a new
decision.

1. **Sessions reuse the playback reports**, not a new endpoint: the
   web player sends `start` / `progress` / `stopped` for a book as it
   does for a video, and the server branches on the item's kind. What
   CL3 still owns is the native client's side (tokens, offline upload,
   the contract); if CL3 wants its own endpoints, they can sit on the
   same `listening` module.
2. **A session runs from play to leaving the book**, pauses included,
   as ABS's does from opening the player to closing it. A pause is not
   a new session; leaving the page, the book ending, or a new start on
   the same book is.
3. **Listening time is the player's measure, capped by the clock**
   (wall time since the previous report + 5 s). ABS takes the client's
   `timeListened`; the cap is Parlour's guard. A client that sends no
   measure is credited with forward movement, under the same cap.
4. **One open session per profile per book.** A new start on the same
   book closes the old one (`replaced`); sessions on different books,
   or on two profiles, stay open side by side.
5. **An hour's silence closes a session** at its last report — the
   span after which the live registry already forgets a session. ABS's
   exact stale rule wasn't read.
6. **Only closed sessions reach the Activity feed** (D29: "the Activity
   feed (closed ones)"); opening one writes nothing, unlike a video's
   start line. An admin stop writes both its own line and the listen.
7. **Stats count a session on the day it started**, in the time zone
   the client names (the web sends the browser's), as ABS dates a
   session by its start. Days with no listening are left out of
   `days`.
8. **The profile's own history and stats show only books it can still
   reach**, as every item query does (A6); an admin sees all of them.
   Sessions are kept indefinitely; the Activity lines follow the
   feed's 90-day retention.
9. **The shelves follow ABS's queries**, including the 60-day window on
   Recently Added, Recent Series and Newest Authors, Listen Again
   ordered by the progress row's update (not `finished_at`), and
   Continue Series ignoring the hide flag. "An author's first book
   here" stands in for ABS's author record's creation time, since
   Parlour's authors are `people` rows (AB7).
10. **Shelf order and visibility are the profile's Home Screen rails**,
    one setting for Home and for each library's Home view, with
    Continue Listening always shown (UI-AUDIO-REFERENCE §4.3; that rule
    is from the Audiobooth app, not ABS's server). The book shelves
    follow the video rails by default.
11. **An audiobooks library opens on its Home view**, as ABS opens a
    library, so AB7's Books list moved to `?view=books`.
12. **Main Home's book shelves span every audiobooks library** the
    profile reaches (ABS's are per library; Parlour's Home spans
    libraries, as Continue Watching does). The existing Recently added
    rail still holds books too, as before.
13. **AB11's reading 6 stands**: the auto-finish rule still runs on
    every progress write. Sessions don't finish a book; the progress
    write does.

### Transcode fallback and audio profiles (AB10, built 2026-11-26)

Built to TODO AB10 ("transcode fallback for book codecs a client
profile can't play (AAC), using CL5's profiles") and ARCHITECTURE §4's
rule that an **explicit, named client profile** decides a stream, never
sniffing. This builds CL5's profiles on the server and uses them for
the web player; the native apps' side (naming their profile, testing
the contents on devices, the CL6 contract) stays with CL5/CL6. ABS
behaviour was read from its server source on 2026-11-26
(`PlaybackSessionManager.js`, `Stream.js`, `Book.js`, `constants.js`;
behaviour only, nothing copied). What each player decodes was read the
same day from MDN's audio codec and container guides, caniuse and
WebKit's Safari 18.4 notes (browsers), Android's Media3 and platform
supported-formats pages (ExoPlayer), and Apple's HLS authoring
specification (AVPlayer). Code: `crates/playback/src/lib.rs`
(`AudioProfile`, `decide_audio`), `crates/server/src/playback.rs` (the
cached-ffmpeg runner the remux now shares, `/aac.m4a`, the book's plan
for Now Playing), `crates/server/src/audiobooks.rs` (`?client=`); web
`routes/book/[id]`, `lib/NowPlaying.svelte`, `lib/types.ts`. No
migration and no new table: the profiles are code, like video's, and
the copies are cache files. The export bundle is untouched (format v1).

**The profiles.** A profile lists **pairs**: a container (ffprobe's
first format name, as the catalog stores it) with the codecs that play
in it. A pair goes in only when a source says the player decodes it in
that container on every version the profile covers; anything uncertain
converts, because a needless conversion costs a wait and a wrong
"direct" costs a book that doesn't play. Clients name a profile the way
they name one for video (`?client=`):

| Source (container / codec) | `web` (browsers) | `android`, `androidtv`, `firetv` (ExoPlayer) | `ios`, `tvos` (AVPlayer) |
|---|---|---|---|
| MP4 (`.m4a`/`.m4b`) / AAC | direct | direct | direct |
| MP3 / MP3 | direct | direct | direct |
| WAV / 16- or 8-bit PCM | direct | direct | direct |
| MP4 / ALAC | AAC | AAC | direct |
| FLAC / FLAC | AAC | direct | direct |
| Ogg (`.ogg`/`.oga`/`.opus`) / Opus, Vorbis | AAC | direct | AAC |
| Ogg / FLAC | AAC | direct | AAC |
| ADTS (`.aac`) / AAC | copied into MP4 | copied into MP4 | copied into MP4 |
| ASF (`.wma`) / WMA | AAC | AAC | AAC |
| anything else (AC-3, 24-bit WAV, MP3 inside MP4, …) | AAC | AAC | AAC |

*CL5 (2026-11-30) corrected the Android column: FLAC, in `.flac` or in
Ogg, converts (ExoPlayer's FLAC needs a platform decoder from API 27).
The confirmed table is in "Audio capability profiles (CL5)".*

**The decision** (`decide_audio`, pure, unit-tested against the table):
a pair the profile lists plays directly; AAC in a container it doesn't
list is **copied** into MP4 (`Remux`, reason `ContainerUnsupported`);
any other codec it doesn't list in that container is **converted to
AAC** (`Transcode`, reason `CodecUnsupported`, or `ContainerUnsupported`
when the profile plays that codec in some other container). A track
whose codec the probe didn't find plays as it is, as an unknown codec
does for video. AAC in MP4 is the fallback because every profile plays
it.

**The API.** `GET /api/v1/audiobooks/{id}?client=<profile>` decides
every track for that profile. Each track gains a `plan` (`action`,
`reason`, `mode` = `direct_play` | `copy` | `transcode`, `delivery` =
`file` | `aac`, `client`), and a track that doesn't play directly gets
the fallback as its `stream_url` (`content_type` `audio/mp4`); `codec`
and `container` stay the source's. Without `client` the answer is
AB3's — every `stream_url` the original file, `plan` null — so existing
callers see no change. An unknown profile name is a 400. The plan also
records which network the request came by (`lan`, `tailnet` or
`public`), which the server works out from the client's address (T19,
D59); a `network` parameter is ignored. Audio has no bit-rate cap, so
the network changes nothing here yet.

**The fallback stream.** `GET /api/v1/stream/{file_id}/aac.m4a` serves
a book track as AAC-LC in MP4, made **once per track** by ffmpeg and
kept under `<PARLOUR_CACHE_DIR>/audio-aac/<file id>/audio.m4a`, with
its index first (`+faststart`), so it is served with HTTP Range like
any file and a player seeks anywhere in it by byte range. It is
authorised exactly as the file is — the same 6-hour stream token (or a
session with library access) — so an admin stop that revokes a book's
tracks revokes their copies too. Until the copy is made the answer is
**503 with `Retry-After: 2`**, as the video remux's playlist is. The
first request for a copy starts it; the book detail starts the copy of
the track the profile will resume in. The recipe: the first audio
stream only; ffmpeg's AAC encoder with its fast coder at 64 kb/s per
channel (mono stays mono, more than two channels fold to stereo); AAC
sources copied instead; tags, pictures and chapters dropped (the
catalog has them). Each copy is stamped with the recipe's version and
the source's size and modification time as the last scan saw them; a
re-scan that sees the file change makes the copy again (one ffmpeg per
track at a time: a copy still being made of the old file finishes
first). A video file's sound is never converted this way (404).

**Reusing the video machinery.** The remux and the fallback now share
one runner (one ffmpeg per output folder, run once, `.ready` / `.failed`
markers, 503 while running), the stream tokens, the plan registry that
Now Playing reads, the live session registry and the Range server. The
**HLS muxer itself is not shared**: the remux maps a video stream
unconditionally (`0:v:0`), so an audio-only file fails there; it writes
HLS, which the book page's `<audio>` would need hls.js for; and it waits
for the whole file before serving anyway, so a progressive `.m4a` gives
the same wait with simpler seeking for every player. The remux's ffmpeg
arguments and its retry after a failure are unchanged.

**Sessions, progress and Now Playing.** Nothing about AB4/AB11/AB8
changes: the web player still reports its listening session through
`POST /api/v1/playback/{start,progress,stopped}` and writes the
book-global position through `PUT /api/v1/audiobooks/{id}/progress`;
auto-finish, hand finish / un-finish, the hide flag, the client
timestamp, Activity and the Home shelves are as built. What's new is
that a book's session in **Now Playing** carries a stream plan when the
book page named its profile: the book detail remembers its plan for the
profile, and the session's start picks it up, as a video's start picks
up playback-info's. The card reads, for example, "Original file → AAC
file (transcode)", "Audio ALAC → Transcoded", "This codec is outside
the client's audio profile, so the audio is converted to AAC."

**Web.** The book page asks for `?client=web`. For a track that plays
through the fallback it waits for the copy (polling with `HEAD`, as the
video player polls the remux playlist), saying "Converting this part of
the book to AAC for this browser… It is kept once made" and showing the
seconds; play, seeks and chapter jumps made meanwhile are kept and
applied when the copy is ready. Playing a converted track, it says why
("Playing an AAC copy: ALAC isn't in the web player's profile."). As
each track starts it asks for the next converted track's copy, so a
multi-track book doesn't wait between tracks. Direct-play books behave
exactly as before.

**Measured on oryx (2026-11-26)** with the runtime image's ffmpeg 5.1,
16 cores: an hour of stereo audio converts in about 61 s with the
default AAC coder and **39 s with the fast coder** (decoding alone:
7 s). So the first play of a converted track waits roughly 40 s per
hour of that track; after that it starts at once.

#### Readings made in AB10 — for the owner's veto

Each is a reading inside TODO AB10/CL5 and ARCHITECTURE §4, not a new
decision.

1. **The browser profile is what every current browser plays**: MP3,
   AAC in MP4, and 16/8-bit WAV. Ogg Opus and Vorbis convert because
   Safari plays Ogg only from 18.4 (macOS 15.4 / iOS 18.4, March 2025);
   FLAC converts because sources disagree on iOS Safari (caniuse yes,
   MDN no); ALAC is Safari-only. Chrome and Firefox would play Ogg and
   FLAC as they are, so this costs them a conversion. The alternative is
   a generous `web` profile (adding FLAC and Ogg), at the price of books
   that fail on older Safari; there is no per-browser profile, because
   telling browsers apart is the sniffing §4 rules out. WAV is in on
   its long-standing support in all three; the pages read didn't settle
   it browser by browser.
2. **The Android profile is ExoPlayer with the platform decoders
   only** (no FFmpeg extension), one profile for phones and Fire TV:
   AAC in MP4, MP3, FLAC (as `.flac` and in Ogg), Opus and Vorbis in Ogg,
   16/8-bit WAV. Out: ALAC and WMA (no platform decoder); AC-3 / E-AC-3
   (no source confirms them, and Amazon's Fire TV spec pages list no
   audio codecs); FLAC, Opus or MP3 inside MP4 (Android 10+ only);
   ADTS (ExoPlayer seeks it only with constant-bitrate seeking turned
   on). ExoPlayer seeks MP3 by its Xing/VBRI index or with that same
   flag: a note for the Android app (CL5/Phase 3).
   *CL5 (2026-11-30): confirmed against Android's pages, except FLAC,
   which now converts (CL5 reading 1).*
3. **The Apple profile is AVPlayer**: AAC and ALAC in MP4, MP3, FLAC,
   16/8-bit WAV; no Ogg container at all (so no Opus or Vorbis), no
   WMA. AC-3 / E-AC-3 are left out although Apple's HLS table lists
   them for A7 and later: no book uses them, and converting is harmless.
   **Lower confidence than the other two:** the Apple documents read
   cover HLS, not files; local MP3, WAV and `.flac` playback (FLAC since
   iOS 11) is from general knowledge. CL5 / S1 should confirm on a
   device.
   *CL5 (2026-11-30): no Apple page read contradicts it. What still
   needs a device is listed in CL5 reading 2.*
4. **Codec and container pairs, not ABS's MIME type.** ABS decides by
   a MIME type taken from the file's extension, so an `.m4b` is
   `audio/mp4` whatever its codec and an ALAC book plays "directly" in
   Chrome and fails. Parlour decides by the probed codec in its
   container.
5. **The profile is named, not asked of the browser.** ABS's web
   client builds its list by asking the browser (`canPlayType`); §4
   says a named profile decides, so the book page names `web`. An
   unknown name is a 400 (video reads an unknown name as `web`; for
   books a typo would quietly pick a profile). No name at all keeps
   AB3's answer, so a native client must name its profile to get the
   fallback (the CL5/CL6 contract).
6. **Per track, not per book.** ABS converts the whole book into one
   stream when any track fails its check (and copies only when the
   first track allows it). Parlour decides each track and converts only
   the ones that need it; the player keeps playing track after track,
   and positions stay book-global. A book of mixed formats (rare) plays
   some tracks as they are.
7. **A kept `.m4a` per track, not a live HLS stream.** ABS streams HLS
   (MPEG-TS segments) from the session's position, restarts ffmpeg
   when a seek lands more than a minute past what it has made, and
   deletes the stream when the session closes. Parlour makes each
   track's copy once and keeps it: seeking anywhere is a byte range,
   every player plays a progressive `.m4a`, and the next listen costs
   nothing. The price is the **first-play wait** above, worst for a
   long single-file book in a format the profile can't play (a 10-hour
   Opus file is about 7 minutes before it starts). A stream made on
   demand around the play position, as ABS does, belongs with Phase 2's
   transcode engine.
8. **The recipe**: ffmpeg's own AAC encoder with its fast coder (1.5×
   the default's speed for speech), 64 kb/s per channel, mono kept,
   more than two channels folded to stereo, the first audio stream
   only, tags/pictures/chapters dropped. ABS sets no bit rate (ffmpeg's
   default) except for AC-3 sources.
9. **AAC in a container the profile doesn't list is copied, not
   re-encoded** (§4's remux), and every profile copies raw ADTS into
   MP4 for exact seeking (ExoPlayer can't seek ADTS by default; browsers
   estimate).
10. **Copies are kept until their source changes** (the stamp: recipe,
    size, modification time as scanned). There is no eviction, as for
    the remux cache; D9's LRU cache index arrives with Phase 2. A copy
    that failed is not retried until its source changes or the server
    restarts (the video remux still retries, as before).
11. **No limit on simultaneous conversions**, as for the remux (D8's
    admission control is Phase 2's). In practice: the resume track per
    book opened, plus the next track per playing page.
12. **Now Playing shows one plan per book**: the furthest-reaching
    decision among its tracks (convert, then copy, then direct), with
    that track's codec, channels and container, as decided when the
    book page loaded. It doesn't change per track: a session is per
    book. A session from a client that named no profile still has no
    plan, as in AB8.
13. **The fallback URL serves any book track to anyone authorised for
    it, whatever the decision** (a client may prefer AAC), and never a
    video file.

### Later in Phase 10 (blocked on decisions)

AB6 metadata providers and embedded covers (D30), AB7 series and
author browsing (D28), AB8 Now Playing, Activity and a
Continue-listening rail (D29/D35), AB9 an importer for progress from
the owner's running Audiobookshelf (D27), AB10 a transcode fallback
for codecs a client can't play (CL5).

*2026-11-24:* all unblocked except AB9, which is **cancelled**
(D27: no ABS import). AB6 follows D30, AB7 follows D28, AB8 follows
D29 + D35; the details are in the list below. *2026-11-26: AB6 is
built (above). AB7 is built (above, "Series and authors (AB7)").
AB11 is built (above, "Aligning with Audiobookshelf (AB11)"). AB8 is
built (above, "Listening sessions and Home shelves (AB8)"). AB10 is
built (above, "Transcode fallback and audio profiles (AB10)"); Phase 10
has no task left but the owner's real-library check in its "Done
when".*

### Follow-up from D28–D35 (where AB1–AB5 differ from ABS)

D28 and D29 say to mirror Audiobookshelf and to write down where the
first slice already differs. Checked against ABS's docs and server
source on 2026-11-24 (behaviour only). Each item is follow-up work,
not yet scheduled in a PR:

1. **Disc folders (AB2).** ABS folds only `CD` / `Disc` / `Disk` +
   1–3 digits directly inside the book folder. AB2 also folds
   `Part N`. Drop `Part` from `disc_folder_number`, so a `Part 1`
   folder is its own folder, as ABS reads it. Check the owner's
   real library for `Part` folders first: the change moves any
   such book's identity (`stable_key`). *Done in AB11, with ABS's
   exact rule (whitespace only, 1–3 digits; AB11 reading 1). The
   library on oryx holds no audiobooks, so the owner's real library
   still needs the check before the change reaches it.*
2. **Series from the folder (AB2/AB7).** ABS reads
   `Author/Series/Title`'s middle folder as the series. AB2 ignores
   it. AB7 adds `series` records and a book ↔ series join with a
   sequence on the link (a book can be in several series), filled
   from that folder and from tags. *Done in AB7: the series folder
   and ABS's series tags; the sequence from the title folder's name
   waits for item 3.*
3. **Title-folder parsing (AB2).** ABS parses the title folder for
   an ASIN `[…]`, a narrator `{…}`, a series sequence (`Vol 1 -`,
   `Book 2 -`, `1.`, decimals), a publish year (`1994 -`,
   `(1994) -`), and a subtitle after ` - ` (subtitle only behind a
   setting, off by default). AB2 uses the folder name raw. *Done in
   AB11; the subtitle setting is per library (AB11 reading 3).*
4. **Which folders count (AB2).** ABS looks only at the three
   folders nearest the book: title, series, author. AB2 takes the
   *top-level* folder as the author fallback, so a deeper layout
   (`Genre/Author/Title`) would credit "Genre". Use the nearest
   author position instead. *Done in AB11. As in ABS,
   `Genre/Author/Title` still reads `Genre` as the author (three
   folders: the middle one is the series); `Genre/Author/Series/Title`
   now credits `Author`.*
5. **Author splitting (AB2).** ABS splits folder-name authors on
   `,` `;` `&` and `and`, and accepts `Last, First`. AB2's
   `split_people` splits on `;` `&` ` / ` and on commas only when
   every part has a space. Match ABS for folder names; keep tag
   splitting under review in AB6. *Folder names: done in AB6. Tag
   splitting kept as AB2 has it (AB6 reading 9). AB11 changed nothing
   here; a narrator from the title folder splits as folder authors
   do.*
6. **Which track's tags (AB2/AB6).** ABS reads tags from the first
   track in disc/track order. AB2 takes each field from the first
   track that *has* it. Small difference; align in AB6 together
   with the precedence list (D30). *Done in AB6.*
7. **Narrators (AB1).** ABS stores narrators as a plain list of
   names on the book; AB1 stores them as `people` with role
   `narrator`. The browsing behaviour (list and filter by narrator)
   is the same either way. Decide in AB7 whether to keep `people`
   rows; nothing user-visible depends on it. *Decided in AB7: keep the
   `people` rows (AB7 reading 9); nothing changes.*
8. **Auto-finish (AB4).** ABS marks finished when the remaining time
   drops below a per-library threshold (default 10 s), or at a
   per-library percentage when set (off by default). AB4 finishes
   only when a client says so. Add the server-side rule with those
   library settings; keep manual mark finished / not finished, and
   reset the position to 0 on a manual un-finish, as ABS does.
   *Done in AB11.*
9. **Hide from Continue Listening (AB4/AB8).** ABS keeps a per-user,
   per-item hide flag that clears when progress next changes. Add
   it to `book_progress` and the API. *Done in AB11 (API only); AB8
   added the shelf and the web control.*
10. **Client timestamp (AB4/CL4).** ABS keeps last-arrival-wins but
    stores the client's own last-update time. AB4 stamps the
    server's time. Accept and store the client's. *Done in AB11
    (`client_updated_at`; AB11 reading 10).*
11. **Podcast progress shares the table (POD1).** ABS keeps one
    progress model for books and episodes; POD1 puts episode
    progress in the same table and shape rather than a parallel
    one (a `kind` column or a generalised name, decided in POD1).
    *Done in POD1: neither — a nullable `episode_id` beside `item_id`,
    exactly one set, each unique per profile; the table keeps its name
    (POD1 reading 2).*
12. **Metadata precedence and match (AB6, D30).** Per-library
    precedence, ABS's order (folder → tags → NFO → `desc.txt` /
    `reader.txt` → OPF → sidecar, later wins), with Parlour's
    `.parlour.json` (D14) in the sidecar slot and ABS's
    `metadata.json` read as an input; manual match; embedded covers
    when the folder has no image. Before building library-wide
    quick match, confirm ABS's default for "overwrite vs fill gaps"
    (not confirmed on 2026-11-24). *Done in AB6. ABS's default was
    confirmed as fill gaps on 2026-11-26.*
13. **No play count (AB8).** ABS keeps no play count; listens are
    sessions. AB8 must not bump `play_count` for books. *Done in AB8:
    a book's playback reports write no `user_data` row at all; listens
    are `listening_sessions` ("Listening sessions and Home shelves
    (AB8)").*

---

## Phase 11 — Podcasts (POD1's schema, POD2's feed checks, POD3's downloads and POD4's feed management built 2026-11-26; POD5's listener API, POD6's web pages and player, POD7's directory search and POD8's playlists, collections and bookmarks built 2026-11-27)

The server owns the feeds. Clients never fetch RSS themselves, which
is what lets a Fire Stick, a tablet and the phone agree.

### Decided 2026-11-24: mirror Audiobookshelf's podcast model (D31, D32)

This supersedes the "to be confirmed" parts of the original sketch
kept below it.

- **Podcasts are a library.** A `podcasts` library (the kind already
  exists) holds shows; profiles reach them through the existing
  per-library access grants. **No per-profile subscriptions**:
  everyone with access sees every show in the library, as in ABS.
  The sketch's "Subscriptions" table is dropped. Progress is per
  profile per episode, in the book progress table (follow-up 11).
- **Only admins add shows** — by searching Apple's (iTunes)
  directory (no key), by RSS URL, or by OPML import (admin-only);
  OPML export too. POD7 becomes Apple search, not Podcast Index.
  *Built in POD7 ("Directory search (POD7)").*
- **The server downloads episodes** (ABS is not a pass-through). An
  episode not downloaded shows in the feed list and can be
  downloaded by hand. *As decided on 2026-11-24, only downloaded
  episodes played and the enclosure redirect was dropped.* **D32 was
  amended on 2026-11-27 (owner): an episode that isn't downloaded
  streams by redirecting to its enclosure**, with the consequences
  the owner accepted (a paid feed's tokenised enclosure URL reaches
  listeners through the redirect, the publisher sees their IP, and a
  redirected stream has no AB10 audio plan). Built in POD5 ("Native
  API (POD5)").
- **Per-show settings**, with ABS's defaults: auto-download new
  episodes (**off**), check schedule (cron, **hourly**), max
  episodes to keep (**0 = all**; when over, delete the oldest, at
  most one per check, regardless of who has heard it), max new
  episodes to download per check (**3**). A show's schedule turns
  itself off after **24** failed checks in a row (with the
  Dashboard notice the sketch already planned). No disk cap.
- **Where episodes go.** ABS writes into the show's folder inside
  the library folder. Parlour's media mounts are read-only, so a
  podcasts library's folder is a **writable folder Parlour owns**,
  set up as an explicit ops step like XFER5's sidecar opt-in, never
  a flipped video/book mount. Which disk on sullivan holds it has
  no ABS equivalent and waits for the owner; it must be answered
  before POD3 runs in production.
- **No ABS equivalent — deferred until Jordan asks:** a
  per-profile follow/hide list (so a show one profile ignores stops
  counting as current for it), showing transcripts (*built in
  P2.0-2*), and server-side Smart Speed / Voice Boost.

**Original shape sketch (2026-11-23, to be confirmed by D31/D32):**
*POD1 (2026-11-26) built the schema; it is "Schema (POD1)" at the
end of this section, and replaces the table bullets below.*

- `podcasts` — feed URL, title, author, description, artwork,
  `etag` / `last_modified`, refresh state and the last error.
- `podcast_episodes` — `guid` (the feed's identity, falling back to
  the enclosure URL), title, published-at, duration, enclosure URL /
  type / size, description, and a local file once downloaded.
- Subscriptions — who follows what (per profile, or server-wide
  with per-profile following; **D31**).
- Episode progress — the same shape as `book_progress` (position,
  finished, last listened), so clients reuse one sync path.

**Fetching.** A `refresh_podcasts` job on the existing Postgres
queue (no new scheduler) uses a conditional GET (ETag /
If-Modified-Since). The RSS 2.0 + iTunes namespace parse is a pure
function, fixture-tested like ffprobe parsing. The Podcasting 2.0
`podcast:chapters` / `podcast:transcript` links are stored as URLs.
Feed errors raise a Dashboard notice after N failures in a row.
Cadence: **D32**.
*Built in POD2 (2026-11-26): "Feed fetch and parse (POD2)" at the end
of this section; N is 3 (POD2 reading 1).*

**Episodes.** Whether the server downloads audio or clients stream
from the publisher, how many it keeps, and **where** they go are
all **D32**. The constraint, whatever the answer: media mounts are
read-only (AGENTS.md), so downloaded episodes need a writable store
of their own (like the artwork and cache dirs), never a flipped
media mount.

**Interface.** Admin or user UI (who may add feeds is **D31**):
add by URL, import/export OPML, refresh now, per-feed settings,
episode lists, and the shared audio player from AB5.

**API (sketch, mirrors Phase 10):** `GET /podcasts`, `POST
/podcasts` `{feed_url}`, `GET /podcasts/{id}` with episodes, `GET
/episodes/{id}/stream` (Range over the local file, or a redirect to
the enclosure if it isn't downloaded, per D32), `GET|PUT|DELETE
/episodes/{id}/progress`, `GET /podcasts/opml`, and the bulk sync
in Phase 12.
*Built in POD5 as `/api/v1/podcasts…` and
`/api/v1/podcast-episodes/{id}…` ("Native API (POD5)"); adding a
show stayed admin-only under `/api/v1/admin/` (POD4, D31).*

### Schema (POD1, built 2026-11-26)

Migration `20261203000000_pod1_podcasts.sql`: the timestamp is an
ordering key only, and the migration was written on 2026-11-26.
POD1 is schema only. Nothing fetches, parses or downloads yet, and
there is no API and no UI. POD2 (feed fetch and parse) and POD3
(download and retention) write these columns, and POD4–POD6 read
them. The flow `crates/server/tests/podcast_schema_flow.rs` checks
the shapes and rules below on a fresh database.

Audiobookshelf's behaviour quoted here was checked on 2026-11-26
against its server source on `master` (the podcast, episode and
media-progress models, the podcast manager and the cron manager).
That reading was for behaviour only, and nothing was copied.

**`podcasts`: one row per feed in a `podcasts` library.**

| Column | What |
|---|---|
| `library_id` | The podcasts library the show is in. Deleting the library deletes its shows. |
| `feed_url` | The RSS address. Unique per library: a feed is in a library once, and another podcasts library may hold it too. |
| `title`, `sort_title` | The feed's title. `sort_title` is made the way the catalog makes it (`parlour_catalog::parse::sort_title`). |
| `author`, `description`, `language`, `explicit`, `podcast_type`, `genres`, `itunes_id` | The show as its feed last described it, with the iTunes namespace used where RSS has no field. `podcast_type` is `episodic` or `serial`. |
| `image_url`, `image_path` | The feed's artwork address, and the copy in Parlour's artwork cache once one is fetched. |
| `folder_path` | Where the show's episodes are written (below). NULL until the show is given one. |
| `etag`, `last_modified` | The validators from the feed's last 200 response. They are kept as the header text and sent back as `If-None-Match` / `If-Modified-Since`. |
| `last_checked_at`, `last_error`, `consecutive_failures` | The refresh state: when the feed was last checked (successful or not), why the last check failed (NULL after a success), and how many checks in a row have failed. |
| `auto_download` | D32: download new episodes on the schedule. **Off** by default. |
| `check_schedule` | D32: a five-field cron expression. Default `0 * * * *` (hourly). |
| `max_episodes_to_keep` | D32: **0** = keep all (default). When over, POD3 deletes the oldest, at most one per check. |
| `max_new_episodes_per_check` | D32: default **3**. 0 means no cap, as in ABS. |

**`podcast_episodes`: one row per feed item that has an enclosure.**

| Column | What |
|---|---|
| `podcast_id` | The show. Deleting the show deletes its episodes. |
| `guid` | The feed's identity for the episode, or the enclosure URL when the item has no guid. A SHA-256 hash stands in for one longer than 2,048 bytes. Unique within the show. |
| `title`, `subtitle`, `description`, `published_at`, `season`, `episode_number`, `episode_type` | As the feed gives them. `episode_type` is `full`, `trailer` or `bonus`. |
| `duration_ms` | The length the feed gives (`itunes:duration`). |
| `enclosure_url`, `enclosure_type`, `enclosure_length` | The audio the feed points at. The URL is required: a feed item without an enclosure isn't an episode. |
| `chapters_url` | The Podcasting 2.0 chapter list's address. Transcripts have a table of their own since P2.0-1 ("Podcasting 2.0 storage"). |
| `file_path`, `file_size_bytes`, `file_duration_ms`, `file_container`, `file_codec`, `downloaded_at` | The local copy once POD3 downloads it: its absolute path, size, probed length, container and audio codec. All NULL until then. `file_path` and `downloaded_at` are set together. No two episodes share a file. |

**Where downloaded files live (D32).** An episode's `file_path` sits
under its show's `folder_path`, and that folder sits inside the
podcasts library's own folder (`library_paths`). That library folder
is the **writable podcast store** D32 describes. It is a folder
Parlour owns, set up as an explicit ops step like XFER5's sidecar
opt-in. It is never a video or book media mount, and never a
read-only mount flipped to writable. POD1 creates no store, changes
no mount and writes nothing to disk. Which disk on sullivan holds the
store is still waiting on the owner, and it must be answered before
POD3 runs in production.

**Subscriptions (D31): none.** There is no `subscriptions` table and
no per-profile follow. A show belongs to a podcasts library, and a
profile reaches it only through that library's `library_access`
grant, the same grant that admits it to an audiobooks library's
books. A profile with the grant sees every show in the library; a
profile without it sees none. That is the whole of "subscriptions
shaped by D31": nothing in the schema expresses it except the
existing grant. The grant path every podcast query takes is:

```sql
podcast_episodes e
JOIN podcasts p ON p.id = e.podcast_id
JOIN library_access a ON a.library_id = p.library_id AND a.profile_id = $profile
```

The per-profile follow / hide list is not built. It has no ABS
equivalent and is deferred until the owner asks.

**Episode progress lives in `book_progress` (D29; follow-up item
11).** ABS keeps one progress model for books and episodes, so
episodes don't get a parallel table:

- `book_progress` gains `episode_id`, which references
  `podcast_episodes` and is deleted with the episode. `item_id` may
  now be NULL.
- A row is a book's (`item_id`) or an episode's (`episode_id`), never
  both and never neither (`book_progress_one_target_check`).
- Each kind of row is unique per profile:
  - `UNIQUE (profile_id, item_id)` replaces the old primary key, so
    AB4's `ON CONFLICT (profile_id, item_id)` upsert is unchanged.
  - `UNIQUE (profile_id, episode_id)` is the episode key.
- Every other column means what it means for a book: `position_ms`,
  `duration_ms`, `finished` / `finished_at`, `last_listened_at`, the
  `hidden` flag, `client_updated_at`, and `updated_at` (the sync
  cursor). Progress is per profile per episode (D31).
- Every existing book query reaches the table through an inner join
  on `item_id`, so an episode's row never appears in a book list, a
  shelf or the book sync (`GET /api/v1/audiobooks/progress`).

**Progress writes for an episode follow AB11's rules unchanged.**
POD5 writes episode progress with the same pure `apply_write`, which
takes these inputs:

- **The episode's length:** `file_duration_ms`, or `duration_ms`
  when there is no file.
- **The finish rule:** the podcasts library's own
  `finish_remaining_seconds` / `finish_percent`, with ABS's 10 s by
  default.

The write behaves as for a book:

- **Position.** A position is clamped to the episode's length and
  stamps `last_listened_at`.
- **Auto-finish.** A position within the finish rule finishes the
  episode. A finished episode that is moved back is unfinished.
- **Manual finish.** Un-finishing by hand puts the position back
  to 0.
- **Hide flag.** A write that changes the position or the finished
  flag clears `hidden`.
- **Timestamps.** `client_updated_at` is stored as the client sent
  it (or the server's time). The last write to arrive wins.

The upsert is the book's, keyed on `(profile_id, episode_id)`. The
flow test makes exactly these writes.

**What later tasks need to know.**

- **POD2.** *Done in POD2, as written here ("Feed fetch and parse
  (POD2)").*
  - **New episodes.** A feed item is the same episode as a stored row
    when its guid matches, or when its date and its enclosure URL, or
    its date and its title, match (D182).
  - **Schedule.** The scheduled check runs only while
    `auto_download` is on (reading 5).
  - **Failures.** Every check stamps `last_checked_at`. A failure
    sets `last_error` and adds one to `consecutive_failures`. The
    24th failure in a row turns `auto_download` off. A successful
    check clears `last_error` and the count. Feeds failing repeatedly
    raise the Dashboard notice.
- **POD3.** *Done in POD3 ("Episode download and retention (POD3)"):
  retention takes the second way, clearing the `file_*` columns
  (POD3 reading 1).*
  - **Store.** It writes into `folder_path` inside the writable
    store, and fills the `file_*` columns and `downloaded_at`.
  - **Retention.** When retention removes an episode, ABS deletes
    the file, the episode and its progress. Here a feed episode keeps
    its row, so POD3 must choose between two ways:
    - delete the row (the progress goes too, by cascade);
    - clear the `file_*` columns, leaving "not downloaded".

    If it deletes the row, the next feed check must not treat the
    episode as new and fetch it again.
- **POD5 / POD6.** *All four done in POD5 ("Native API (POD5)").*
  - **Playback.** AB10's audio plan reads `file_container` /
    `file_codec`. The AAC fallback serves only `kind = 'audiobook'`
    files today and needs widening. *POD5: widened to downloaded
    episodes.*
  - **Sessions.** `listening_sessions` is still book-only (`item_id`
    NOT NULL). An episode's listening session needs the same
    `episode_id` treatment. *POD5: given it.*
  - **Explicit shows.** `explicit` is stored, but nothing yet decides
    how a grant's `max_rating` treats an explicit show (ABS has a
    per-user "explicit content" permission instead). That is POD5's
    to raise. *Decided as D41 (2026-11-27): a per-profile flag, on by
    default; `max_rating` plays no part.*
  - **Settings API.** AB11's settings API (`…/audiobook-settings`)
    accepts audiobooks libraries only, so editing a podcasts
    library's finish rule needs it widened (POD4/POD5).
    *POD4 left it to POD5, which writes the first episode progress
    (POD4 reading 10). POD5 added a podcasts twin,
    `…/podcast-settings`.*
- **Bundle (format v1 unchanged).** `podcasts` and `podcast_episodes`
  are *left out* in `coverage.rs`:
  - The shows are an admin's deliberate work. Their place in the
    bundle is later work (a format change); until then they are added
    again on a new host, or carried by POD4's OPML export.
  - The episode list is rebuilt by the new host's feed checks, and
    downloaded files live in the old host's store.
  - Episode progress rows are part of `book_progress`, which stays
    *Proposed*. **D36 is still open**, and no episode progress is
    carried.

#### Readings made in POD1 — for the owner's veto

1. **Shows and episodes are their own tables, not `media_items`
   rows.**
   - *Why:*
     - TODO and the plan name `podcasts` / `podcast_episodes`.
     - The `media_items` kinds are mirrored by bundle format v1
       (`ItemKind`), and every `media_items` row travels in
       `catalog.json`. New kinds would change format v1, which this
       step may not do.
     - An episode isn't a file a scan found: until it is downloaded
       it has no file at all.
   - *Cost:* a show or episode gets none of the item machinery for
     free (search, the `images` table, Activity's item links). POD5
     and POD6 build their own paths. This is the one place podcasts
     part from ARCHITECTURE §7's "one catalog", which now says so.
2. **Episode progress shares `book_progress`, not a parallel table.**
   - *How:* a nullable `episode_id` beside `item_id`, exactly one of
     them set, each unique per profile.
   - *Why this mechanism:*
     - There is no `kind` column: which id is set says what the row
       is, the role of ABS's media-item type.
     - The table keeps its name. Renaming it (e.g. `audio_progress`)
       would touch every book query for no change in behaviour; it
       would be one migration later if wanted.
   - *Detail:* the old primary key became `UNIQUE (profile_id,
     item_id)`, which every existing upsert still finds.
3. **Every feed episode gets a row; only downloaded ones have a
   file.**
   - *ABS differs:* it stores only downloaded episodes and reads the
     rest from the feed live.
   - *Why rows here:*
     - The TODO line names the local file as a column of the episode.
     - The behaviour D32 describes is the same either way: a feed
       list in which undownloaded episodes are marked and can be
       downloaded by hand.
     - Rows also give CL2 "new episodes" to sync.
4. **An episode's identity is its `guid`, unique per show.**
   - The enclosure URL stands in when the item has no guid (the
     plan's sketch).
   - An item without an enclosure is not stored.
5. **The schedule is `auto_download`, as in ABS.**
   - *What ABS does:* it schedules a show's check only while
     auto-download is on, and the 24-failure rule turns
     auto-download off. So there is no separate "schedule on" flag,
     and `check_schedule` is kept when it turns off.
   - *Consequence:* with ABS's default (auto-download off), a show is
     not checked on its own until an admin turns auto-download on.
     Until then its list refreshes when an admin asks (POD4's
     "refresh now"). Phase 11's "Done when" needs auto-download on
     for its feed.
   - *If vetoed:* a separate flag is one column.
6. **The failure count is stored.**
   - *ABS differs:* it keeps the count in memory, so a restart resets
     it.
   - *Why stored:* Parlour's checks run as jobs on the Postgres
     queue, so the count lives with the show and survives restarts.
     It stays at its value after auto-download turns off, until the
     next successful check, so the Dashboard notice can show it.
7. **Per-show settings are columns on `podcasts`.** That is how
   per-library settings are stored (columns on `libraries`). The
   defaults are ABS's: off, hourly as cron, 0, 3. A cron expression,
   not an interval, because ABS's schedule is one.
8. **Conditional GET state is stored, though ABS has none.**
   - ABS fetches feeds with a plain GET.
   - Parlour's TODO asks for ETag / Last-Modified. Listeners see no
     difference, and publishers get fewer full downloads.
   - The validators are kept as raw header text and sent back
     verbatim.
9. **Two lengths per episode.**
   - `duration_ms` is the feed's, for the list before a download.
   - `file_duration_ms` is the downloaded file's, and is what
     progress clamps and auto-finishes against. Only downloaded
     episodes play, so that is the length a listener hears.
   - The feed's length is the fallback when there is no file (for a
     mark-finished on an undownloaded episode, if POD5 allows one).
     *Since D32's amendment (2026-11-27) an undownloaded episode plays
     through the redirect, so POD5 takes every write on it, against
     the feed's length (POD5 reading 5).*
10. **Episodes auto-finish under their podcasts library's rule.**
    - AB11's `finish_remaining_seconds` / `finish_percent` are on
      every library row, so ABS's 10 s applies to episodes by
      default.
    - ABS's progress code applies the same rule to both kinds.
11. **Files have absolute paths and one owner.**
    - `folder_path` and `file_path` are absolute, as
      `media_files.path` is.
    - A file belongs to one episode.
    - The show's folder is NULL until POD3/POD4 names it (ABS fixes a
      show's folder when it is added).
      *POD3 names it at the first download, and POD4 keeps that
      (POD4 reading 2).*
12. **More of the feed is kept than the plan's sketch listed.**
    - *Added, show:* `sort_title`, `language`, `explicit`,
      `podcast_type` (a serial show lists its episodes oldest
      first), `genres` and `itunes_id` (POD7 can mark a search result
      already added). ABS keeps the same.
    - *Added, episode:* `subtitle`, `season` and `episode_number` (as
      integers; ABS keeps text, and a feed's non-numeric value is
      dropped), and `episode_type`.
    - *Not kept:* episode artwork, the raw `pubDate` text, the feed's
      `<link>` and chapter bodies. A later task adds a column if its
      screen needs one.

### Feed fetch and parse (POD2, built 2026-11-26)

POD2 fills POD1's tables from the feeds. A show's feed is fetched
with a conditional GET and read by a pure parser. The show's row and
one row per feed episode are then brought in line with it. This runs
as a `refresh_podcasts` job on the Postgres queue at the show's D32
schedule, and feeds that keep failing raise a Dashboard notice.

POD2 needs no migration: every column it writes is POD1's. Nothing
is downloaded, no file is written, no mount changes, and there is no
API and no UI. POD3 downloads, and POD4–POD6 manage and show. The
flow `crates/server/tests/podcast_refresh_flow.rs` runs all of it
against a local stub feed host on a fresh database.

**The parser** (`parlour_catalog::podcast_feed`) is pure: bytes in,
POD1's shapes out. It is fixture-tested against
`crates/catalog/tests/fixtures/podcasts/`, which holds an episodic
feed, a serial feed, a feed of odd items, one that uses Podcasting 2.0
under another prefix and an HTML page.

- **What it reads.** RSS 2.0 with the iTunes namespace, plus
  Podcasting 2.0 (below). Elements are recognised by their usual prefixes
  (`itunes:`, `podcast:`, `content:`), ignoring case. The root must
  be `<rss>` with a `<channel>`. Anything else (Atom, an HTML page)
  is a failed check.
- **The show:**

  | Field | Where it comes from |
  |---|---|
  | `title` | `<title>` |
  | `author` | `itunes:author`, else `<author>` |
  | `description` | `<description>`, else `itunes:summary` |
  | `language` | `<language>` |
  | `explicit` | `itunes:explicit`: `yes` / `true` / `explicit` mean explicit |
  | `podcast_type` | `itunes:type`: `episodic` or `serial`, else none |
  | `genres` | every `itunes:category` `text`, sub-categories included, each once |
  | `image_url` | `itunes:image`'s `href`, else `<image><url>` |

- **An episode** is an `<item>` with an enclosure URL. An item
  without one is not stored (POD1 reading 4).

  | Field | Where it comes from |
  |---|---|
  | `guid` | `<guid>`, or the enclosure URL when the guid is missing or blank. A SHA-256 hash of either when it is longer than 2,048 bytes, which the database's index wouldn't take |
  | `title` | `<title>`, else `itunes:title`, else empty |
  | `subtitle` | `itunes:subtitle` |
  | `description` | `<description>`, else `content:encoded`, else `itunes:summary`, kept as the feed's HTML |
  | `published_at` | `pubDate` (below) |
  | `duration_ms` | `itunes:duration` (below) |
  | `season`, `episode_number` | `itunes:season` / `itunes:episode`: whole numbers 0 or more only; `Two`, `4a`, `-2` are dropped (POD1 reading 12) |
  | `episode_type` | `itunes:episodeType`: `full`, `trailer` or `bonus`, else none |
  | `enclosure_*` | the first `<enclosure>`'s `url`, `type` and `length`. A length of 0, or one that can't be read, is none |
  | `chapters_url` | `podcast:chapters`' `url` |
  | transcripts | every `podcast:transcript` with an address (P2.0-1) |

  If a feed repeats a guid, the first item with it is kept.
- **Podcasting 2.0 (P2.0-0).** Any prefix counts when the feed binds it
  to `https://podcastindex.org/namespace/1.0`, or to that document's
  address on GitHub. The prefix `podcast` counts however it is bound, and
  when it isn't declared. A declaration XML forbids is ignored rather
  than failing the feed. The parser returns every transcript with its
  type, `language` and `rel`, up to 50 per episode and each address once.
  It keeps every other `podcast:*` element of the show and of each
  episode with its attributes, text and children, up to 1,000 each and 8
  deep. "Podcasting 2.0 storage (P2.0-1)" says where they go.
- **Durations.** `H:MM:SS`, `M:SS` or plain seconds, the seconds
  possibly with a fraction. Minutes past 59 are read as written
  (`75:30` is 75½ minutes). Empty, 0, `abc`, `1:2:x` or four parts
  give no duration.
- **Dates.** RFC 822 first, then ISO 8601. A wrong weekday is ignored.
  A zone name RFC 822 doesn't know (`BST`) is read as UTC. A date that
  can't be read is no date.
- **Text.** Single-line fields have their white space folded. Feed
  bytes that aren't UTF-8 are read as Latin-1. The common HTML
  entities (`&nbsp;`, `&mdash;` …) are read, and unknown ones are
  kept as written.

**A check** (`parlour_catalog::podcasts::check_podcast`):

1. **Fetch.** The feed is fetched with the stored validators sent
   back as `If-None-Match` / `If-Modified-Since`. Only a 200 or a 304
   is an answer. Any other status, a network error, a timeout (60 s)
   or a body over 64 MB is a failed check. Redirects are followed,
   and the stored `feed_url` is not rewritten.
2. **304.** The show is left alone except for its refresh state:
   `last_checked_at` is stamped, and `last_error` and
   `consecutive_failures` are cleared.
3. **200.** The body is parsed. If it can't be read, the check fails
   and the response's validators are **not** kept (a later 304 must
   never hide a broken feed). If it reads, one transaction does
   this:
   - The show's fields are set as the feed now describes them. A
     feed without a title keeps the stored one, and a field the feed
     no longer has is cleared. `itunes_id`, `image_path`,
     `folder_path` and the D32 settings are never touched by a check.
   - The new validators are stored (a 200 without them clears them).
   - The check is stamped and the refresh state cleared.
   - `updated_at` moves only when a show field really changed.
4. **Episodes.** Each feed episode is matched to a stored row:
   - first by guid, across the whole feed;
   - then by date and enclosure URL, and after that by date and title,
     among rows no feed item has claimed. An item without a date needs
     the same address and the same title (D182);
   - a row is matched once.
   
   An unmatched feed episode gets a new row, with the file columns
   empty (POD1 reading 3). A matched row whose feed-described values
   changed (title, dates, enclosure, links …) is updated. It keeps
   its stored guid, and its file columns are never touched. A stored
   episode the feed no longer lists is left alone, because retention
   is POD3's.
5. **Failure.** `last_checked_at` is stamped, `last_error` is set
   (at most 500 characters), and `consecutive_failures` goes up by
   one. The failure that brings the count to **24** (D32) turns
   `auto_download` off, and that moves `updated_at`. `check_schedule`
   is kept. What the database refuses is a failure of that show too,
   with "the feed couldn't be stored: …".

**The feed URL is kept out of sight.** A paid feed's URL carries a
private token. So the URL is not written to the log, to a job's error
list or to a notice, and fetch errors drop it (`without_url`).
Failures are listed by the show's title.

**The schedule and the job** (`crates/server/src/podcasts.rs`):

- **Due.** A show is due when its `auto_download` is on (the schedule
  switch, POD1 reading 5) and its `check_schedule` has fired since
  `last_checked_at`. A show never checked is due at once. Firings
  missed while the server was down add up to one check, not several.
- **The cron expression** has five fields (minute, hour, day of
  month, month, day of week) with lists, ranges, steps and English
  names (`parlour_jobs::cron`). It is read in UTC, as the nightly
  tick is. An expression Parlour can't read is treated as the hourly
  default and logged; POD4 will refuse one at input.
  *POD4 does ("Managing feeds (POD4)").*
- **The tick.** Once a minute, if any show is due, a tick queues one
  `refresh_podcasts` job `{"trigger": "schedule"}`. It doesn't when a
  refresh job is already waiting, or when one started within the
  hour is still running (a restart can leave a `running` row behind).
- **The job.** It has a worker of its own, so a slow feed never holds
  up a scan. When it runs, it checks the shows due at that moment,
  one after another. The job's progress counts shows, and each feed
  failure is listed on the job under the show's title. A feed's
  failure doesn't fail the job, and doesn't keep the other shows from
  their checks. The
  result is a summary: checked, not modified, updated, failed, new
  and changed episodes, and schedules turned off.
- **One show by name.** A job queued as `{"podcast_id": …}` checks
  that one show whatever its schedule says. That is what POD4's
  "refresh now" will queue. A check by hand counts toward the
  failures like any other.

**The Dashboard notice** (`notices.rs`, reconciled once a minute
with the others):

- **When.** A show raises one notice, `podcast_feed_failing:{id}`,
  from its **3rd** failed check in a row.
- **What it says.** The summary is "The feed for *show* has failed
  *n* checks in a row". The detail holds the show's id, title and
  library, the count, the last error and `auto_download`.
- **Severity.** It is a warning, and becomes an error from the 24th
  failure. Once the 24th failure has turned the schedule off, the
  summary adds "its scheduled check is off". The severity change
  brings back a notice an admin dismissed.
- **Clearing.** A successful check (200 or 304) resets the count, and
  the next pass resolves the notice.
- **No link.** The Alerts rail has no link for it until POD4 gives
  shows a page. *POD4 did: the notice links to the show's page
  ("Open the show").*

**Unchanged.** The bundle stays at format v1, with no table change
and nothing new in `coverage.rs`. `podcasts`, `podcast_episodes` and
episode progress stay out of it. D36 is still open. The only web
change is the job's name on the Jobs page ("Podcast feed check").

#### Readings made in POD2 — for the owner's veto

1. **The notice starts at the 3rd failure in a row.**
   - *What:* a warning from the 3rd failure, an error from the 24th.
   - *Why:* the plan said "after N failures", and no decision names
     N. ABS has no such notice, so there is nothing to mirror. With
     the hourly default, 3 is about three hours of failing, which a
     host's one-off hiccup doesn't reach.
   - *If vetoed:* `FEED_FAILING_NOTICE_AT` is one constant.
2. **Schedules are read in UTC.**
   - *ABS differs:* it reads them in the server's local time.
   - *Why UTC:* the container has no `TZ` set, so its local time is
     UTC anyway, and the nightly tick already uses UTC. The hourly
     default is the same either way.
   - *If vetoed:* a daily or weekly schedule would follow a
     configured zone instead.
3. **A show never checked is due at once, and missed firings make
   one catch-up check.**
   - *ABS differs:* ABS fetches the feed when a show is added, and
     its cron doesn't catch up after downtime.
   - *Here:* turning auto-download on for a show checked days ago
     checks it on the next tick, once.
4. **Only five-field cron is read.**
   - An unreadable schedule is treated as hourly and logged, not
     treated as a failed check. Nothing can store one until POD4,
     which will refuse it at input.
   - ABS's cron library also accepts a sixth, seconds field. Its UI
     writes five fields.
5. **One job per tick checks every show that is due, not one job per
   show.**
   - *Why:* the Jobs page gets one row per round instead of one per
     show.
   - *The job:* it lists failures by show, and a feed failure doesn't
     fail it.
   - *By hand:* a job naming one show (`podcast_id`) is the hook for
     POD4's "refresh now".
6. **Each 200 rewrites the show's described fields.** POD1's table
   says "as its feed last described it". A missing title keeps the
   stored one, and other missing fields are cleared. Whether ABS's
   own scheduled check refreshes a show's details was not re-checked
   in this run. If the owner wants checks to add episodes only, it is
   one condition.
7. **Matched episodes are refreshed from the feed.**
   - *What:* when a publisher edits an episode (a title, a new
     chapters link, a moved enclosure), the stored row follows.
   - *Kept:* the row's guid stays as stored, so its identity holds
     even when it was matched by enclosure URL. The `file_*` columns
     are never touched.
   - *ABS:* it shows undownloaded episodes from the feed as it is
     now (POD1 reading 3), and this keeps the list the same.
8. **Matching order: guid first across the whole feed, then
   enclosure URL among the rows left.** *Since D182 the date must agree
   too, and a title does in place of the URL.*
   - That order means a re-issued guid never steals a row another
     item holds by guid.
   - Each row is matched once, and a feed's repeated guid keeps its
     first item.
9. **Validators come only from a 200 that parsed.** A broken 200
   fails the check and leaves the old validators alone. A 304 counts
   as a successful check (it clears the error and the count).
10. **Fetch limits.**
    - 60 s per fetch, 15 s to connect, 64 MB per feed.
    - Up to 10 redirects are followed, and the stored URL is not
      rewritten on a permanent one (POD4 can offer that; it didn't,
      POD4 reading 11).
    - Parlour's own User-Agent, with no contact address.
    - Any status but 200/304 is a failure.
11. **The feed URL never leaves the database.**
    - It isn't written to logs, job errors or notices, because paid
      feeds put a private token in it.
    - Errors read "the feed answered HTTP 503", "could not fetch the
      feed: it took too long", "not an RSS feed (the document's root
      is <html>)".
12. **The parser is lenient where real feeds are untidy.**
    - *Dates:* a wrong weekday is ignored. A zone RFC 822 doesn't
      know (`BST`, `CEST`) is read as UTC, so it may be an hour or
      two off rather than missing.
    - *Lengths:* a duration or an enclosure length of 0 is none.
      Minutes past 59 are read as written.
    - *Text:* Latin-1 is read when the bytes aren't UTF-8, and common
      HTML entities are read.
    - *Descriptions:* kept as the feed's HTML. Showing them safely is
      POD6's.
    - *Transcripts:* the first one the item lists is stored. Showing
      transcripts is deferred (D35). *P2.0-1 stores them all, and
      P2.0-2 shows them.*
13. **After the 24th failure, the count keeps counting.**
    - Checks by hand still count.
    - Turning auto-download back on without a success gives the feed
      one scheduled check: one more failure turns it off again, and a
      success resets the count.
    - A success never turns auto-download back on by itself.

### Episode download and retention (POD3, built 2026-11-26)

POD3 downloads episodes into the writable podcast store and keeps each
show to its D32 limit. It rides on POD2's `refresh_podcasts` job: the
same worker and the same run, right after a show's check, so there is
no second scheduler. Nothing is added to the API or the UI. POD4 manages
feeds and episode lists, and POD5/POD6 play episodes.

There is no migration: every column POD3 writes is POD1's. The flow
`crates/server/tests/podcast_download_flow.rs` runs all of it on a
fresh database. It uses a local stub feed-and-enclosure host, real
ffprobe, and a throwaway folder as the store. The code is
`parlour_catalog::podcast_download` (store, download, retention),
`parlour_catalog::podcasts::refresh_podcasts` (the run), and
`crates/server/src/podcasts.rs` (the job).

Audiobookshelf's behaviour quoted here was checked on 2026-11-26
against its server source on `master` (its podcast manager and podcast
controller). That reading was for behaviour only, and nothing was
copied.

**The store (D32).**

- **What it is.** A podcasts library's folder (its `library_paths`
  row) is the writable podcast store. If a library has several
  folders, the first by path is used. Setting it up is the explicit
  ops step:
  1. Mount a writable folder that Parlour owns.
  2. Create a podcasts library with that folder.

  The store is never a video or book media mount, and never a
  read-only mount flipped to writable. Parlour never creates the
  store's own folder, only the show folders inside it.
- **Overlap guard.** A store that is, contains or sits inside any
  other library's folder is refused for every download, naming the
  library it overlaps. So a podcasts library pointed into `/media`
  writes nothing.
- **The oryx test instance.** `docker-compose.yml` mounts a named
  volume, `parlour-podcasts`, at `/podcasts`. It sits beside the
  artwork and cache volumes, under the instance's own data. After the
  owner's next `docker compose up -d`, an admin creates a podcasts
  library whose folder is `/podcasts` (Server → Library already allows
  it). This run did not restart or change the live instance.
- **Production.** Which disk on sullivan holds the store is **still
  to be decided** (D32: no ABS equivalent, deferred until Jordan
  asks), and it must be answered before POD3 runs there. The answer
  replaces the named volume with a bind mount such as
  `/srv/podcasts:/podcasts`.
- **A show's folder** (`podcasts.folder_path`) is named the first
  time an episode is downloaded for the show:
  - **The name** is the show's title as a safe name: no `/ \ : * ? " < > |`
    or control characters, white space folded, no leading or trailing
    dots, at most 150 bytes, and `Podcast` if nothing is left.
  - **Clashes.** If another show holds the name, or a folder of that
    name is already on disk (not Parlour's to share), the show gets
    ` (2)`, ` (3)` and so on.
  - **After that** the stored folder is used even when the title
    changes. If the folder disappears, it is made again inside the
    store.
- **Never scanned.** A podcasts library's rows come from its feeds,
  so a library scan (the nightly one scans every library) does nothing
  for it. Before POD3 a scan walked a podcasts library as if it held
  videos, and a video podcast's `.mp4` in the store would have become
  a film.

**New episodes (the scheduled path).** After a successful check (a
200 or a 304) of a show with `auto_download` on, the run downloads the
show's new episodes. It works out which ones as Audiobookshelf does:

- **The cutoff** is the publish date of the newest downloaded episode.
  When none is downloaded, it is the show's previous check
  (`last_checked_at` before this check). For a show never checked, it
  is the time the show was added (`created_at`).
- **New** means not downloaded and published strictly after the
  cutoff. An episode without a date is never new.
- **Order and limit.** Newest first (the guid breaks ties), at most
  the show's `max_new_episodes_per_check` (default 3; 0 = no cap).

So:

- **The back catalogue** of a newly added show is never downloaded on
  its own.
- **A later check** never works through older episodes: once the
  newest download moves the cutoff, everything older is old.
- **Retention.** An episode it took back to "not downloaded" is older
  than the newest download, so a check never fetches it again.

A check by hand (`{"podcast_id": …}`) downloads in the same way when
the show's `auto_download` is on, and only checks the feed when it is
off.

**A download** (`podcast_download::download_episode`):

1. **The show's folder** is found or named (above). If that fails,
   the download fails.
2. **Fetch.** The enclosure is fetched into a hidden temporary file,
   `.{episode id}.part`, in the show's folder. Only a 200 is an
   answer; redirects are followed. The download fails when:
   - nothing arrives for 60 s;
   - it takes over 3 hours;
   - it passes 4 GB;
   - it arrives empty.
3. **Probe.** The file is probed with ffprobe the way the scanner
   probes a book's tracks (`audiobooks::probe_audio`). A file with no
   audio stream ffprobe can read is a failure (an HTML paywall page,
   say).
4. **Name and rename.** The file is renamed into place as the
   episode's title, made safe as above (`Episode` if nothing is left).
   - **The extension** is the enclosure URL's, when it is a known
     audio one. Otherwise it comes from the probed container (`mov` →
     `m4a`), then the MIME type, else `audio`.
   - **Clashes.** If that name is on disk or is another episode's
     file, the name gets the episode's short id (` [1a2b3c4d]`), then
     its full id.
5. **The row.** Only then are `file_path` (absolute), `file_size_bytes`,
   `file_duration_ms`, `file_container`, `file_codec` and
   `downloaded_at` filled, in one update:
   - **Container** is ffprobe's first format name, as for book tracks.
   - **Codec** is the default audio stream's, else the first one's.

**A failure leaves no trace on disk.** On any failure the temporary
file is removed, nothing is renamed, and the row stays undownloaded
with every `file_*` column NULL. If the row can't be written after the
rename, the file is removed again. So a failed or partial download
never leaves a file an episode row points at.

**How failures are reported.**

- **On the job.** Each failure is listed under "*show* — *episode*",
  for example `the enclosure answered HTTP 404` or `the download could
  not be read: …`.
- **Never the URL.** The enclosure URL is never written to the log or
  the job, because paid feeds put a private token in it. Request
  errors drop it (`without_url`).
- **The job.** A download failure doesn't fail the job; only a
  database error does.
- **Retries.** A failed new episode is tried again by the next check
  only while it is still new, which means something newer had already
  been downloaded. Otherwise it waits to be downloaded by hand.

**Download by hand.** A `refresh_podcasts` job queued as
`{"episode_id": …}` downloads that one episode whatever its show's
schedule or `auto_download` says. That is the hook POD4's "download"
will queue, mirroring POD2's `{"podcast_id": …}` for "refresh now".

- **No feed check.** It doesn't check the feed.
- **Already downloaded.** An episode that already has a file is left
  alone (`already_downloaded` in the result).
- **No retention.** Retention doesn't run, as in Audiobookshelf, where
  only automatic downloads trigger it.
- **Bad ids.** A job whose `episode_id` isn't an id fails. One naming
  an episode that doesn't exist does nothing.

**Retention** (`podcast_download::apply_retention`):

- **When it runs.** Once after the downloads of every successful check
  of a show with `auto_download` on.
- **What it does.** When the show holds more downloaded episodes with
  a publish date than its `max_episodes_to_keep` (0 = keep all, the
  default), it removes the oldest: by `published_at`, then guid.
- **At most one per check.** Lowering the limit from 10 to 3 trims one
  episode per check until three are left.
- **What counts.** Episodes downloaded by hand count toward the limit.
  Episodes without a date are neither counted nor removed.
- **Removal:**
  1. The file is deleted from disk (a file already gone is fine).
  2. Then the row's `file_*` columns and `downloaded_at` are cleared.
     The row, its progress and everything the feed describes stay.
     The episode is "not downloaded" again and can be downloaded by
     hand.
- **If the file can't be deleted**, the row is left as it was and the
  failure is listed on the job under "*show* — *episode*".

**The job's result** adds these counts to POD2's: `downloaded`,
`download_failed`, `already_downloaded`, `removed` and
`remove_failed`. The Jobs page now calls the job "Podcast check and
download" (it was "Podcast feed check"). Its failure notice changed to
match.

**Feed client.** The client feed checks use now carries no overall
time limit, so long downloads can share it. The 60 s limit is set on
each feed request instead, so feed checks behave as before.

**Unchanged.**

- **Bundle.** It stays at format v1, with no table change and nothing
  new in `coverage.rs`. `podcasts`, `podcast_episodes` and episode
  progress stay out of it.
- **Downloaded files.** They stay in the old host's store. A show that
  moves comes back with its episodes not downloaded.
- **D36** is still open.

#### Readings made in POD3 — for the owner's veto

1. **Retention clears the file and keeps the episode (option b), with
   its progress.**
   - *ABS differs:* it deletes the file, the episode record and its
     listening progress.
   - *Why (b):*
     - Here every feed episode has a row whether or not it is
       downloaded (POD1 reading 3). ABS's feed list still shows a
       removed episode, not downloaded and downloadable by hand,
       which is exactly the row (b) leaves.
     - Deleting the row (a) would make POD2's next check insert it
       again as a new row. Stopping that needs a record of removed
       guids, which is a migration, for no difference a listener
       sees.
     - The kept progress means a finished episode still reads as
       played, and a re-download resumes.
   - *If vetoed:* deleting the episode's `book_progress` rows as well
     is one statement. Deleting the row needs that tombstone.
2. **"New" is ABS's rule: published after the newest download, else
   after the previous check, else after the show was added.**
   - *Why:* it is what ABS's scheduled check does. It means a
     retention-cleared episode, an older episode or a show's back
     catalogue is never fetched on its own.
   - *Cost:* if a show's first new episode fails to download, it isn't
     retried by the next check, because the cutoff has moved on with
     the check. It waits for a download by hand. An episode without a
     publish date is never downloaded automatically.
3. **Newest first.**
   - ABS takes the new episodes in the feed's own order, which is
     newest first in nearly every feed.
   - Sorting by date gives the same result on those feeds and the
     right one on the rest.
4. **Retention runs once per successful check, whether or not the
   check downloaded anything.**
   - *ABS differs:* its code removes at most one episode after each
     automatic download.
   - *Why:* D32's text is "at most one per check", and this follows
     it. It also means a lowered limit is reached one episode per
     check even when nothing new arrives.
   - *Not run:* after a failed check, or after a download by hand
     (ABS doesn't run it there either).
5. **What retention counts.**
   - Downloaded episodes with a publish date, including ones
     downloaded by hand. The oldest goes first, by date then guid.
   - Undated episodes are neither counted nor removed, as in ABS.
6. **The store is the podcasts library's folder.**
   - The first by path if there are several. Parlour never creates it.
   - A store overlapping any other library's folder is refused.
   - On oryx it is a `parlour-podcasts` volume at `/podcasts`.
   - Production's disk is still to be decided (D32).
7. **Folder and file names.**
   - The show's folder is named once, from its title, and kept when
     the title changes.
   - An episode's file is its title plus an extension.
   - Clashes get ` (2)` for folders and the episode's short id for
     files. ABS appends a random id.
   - A folder already on disk that Parlour didn't name is never
     shared.
8. **Temp file, probe, then rename.**
   - Only a file that probes as audio is kept.
   - If the server stops between the rename and the row update, the
     file can be left with no row pointing at it, never the reverse.
     The next attempt picks a fresh name. Nothing tidies such a file
     yet.
9. **Download limits.**
   - 60 s without data, 3 hours in all, 4 GB per file, 15 s to
     connect, redirects followed, only a 200 accepted.
   - D32 has no disk cap, and none is added. The 4 GB is a per-file
     sanity limit.
10. **Failures are on the job, not the episode.**
    - No column records a failed download (no migration).
    - The job lists each failure by show and episode title.
    - POD4's episode list will show "not downloaded", and the error is
      on the Jobs page.
11. **Download by hand rides on `refresh_podcasts`.**
    - The payload is `{"episode_id": …}`, the same worker as the
      checks, so a download by hand never races a check of the same
      show.
    - It skips an episode that already has a file. ABS would download
      a second copy.
12. **Podcasts libraries are never scanned.** The scanner returns an
    empty report for them. This also covers the file watcher and the
    nightly scan.

### Managing feeds (POD4, built 2026-11-26)

POD4 gives admins the screens and API to manage a podcasts library's
shows: add a show by its feed address, import and export OPML, refresh
a show now, download an episode by hand, and edit a show's D32
settings. Shows get a management page, and the Dashboard's
failing-feed notice links to it. Listening is not here: the listener
API is POD5's, and the podcast pages and player are POD6's.

There is no migration: every column POD4 writes is POD1's. The bundle
stays at format v1, with nothing new in `coverage.rs`. The flow
`crates/server/tests/podcast_manage_flow.rs` runs it all on a fresh
database, against a local stub feed and enclosure host (never the real
internet), with real ffprobe and a throwaway store.

- **The code:**
  - `crates/server/src/podcast_admin.rs` holds the routes.
  - `parlour_catalog::podcasts` gains `add_podcast`,
    `check_feed_url` and `ShowSettings`.
  - `parlour_catalog::opml` is the OPML reader and writer.
- **The pages:** Server → Podcasts (`/admin/podcasts`) and a show's
  page (`/admin/podcasts/{id}`).

Audiobookshelf's behaviour cited in this section and its readings
(what ABS does on add, on OPML import, on removal) is from general
knowledge of ABS. Unlike POD1–POD3, it was **not** re-checked against
ABS's source in this run, so treat those remarks as unconfirmed.
Nothing was copied. The D31/D32 rules themselves are as decided.

**Who (D31).** Every POD4 route is under `/api/v1/admin/` and answers
404 to anyone who isn't an admin, as the rest of the Server area does.
Admins manage every podcasts library, whatever their own profile's
grants say, as on Server → Library. Everyone with access to a podcasts
library sees every show in it: there are no subscriptions, and the
grant path is POD5/POD6's.

**The API.**

| Route | What |
|---|---|
| `GET /api/v1/admin/libraries/{id}/podcasts` | The library's shows, by sort title. For each: episodes, downloaded, last check, last error, failures in a row, `auto_download`, `check_schedule`. |
| `POST /api/v1/admin/libraries/{id}/podcasts` `{"feed_url"}` | Add a show (below). 201 with the show page's data. |
| `POST /api/v1/admin/libraries/{id}/podcasts/opml` | Import: the OPML file is the request body. 200 with a report. |
| `GET /api/v1/admin/libraries/{id}/podcasts/opml` | Export: the library's shows as an OPML file download. |
| `GET /api/v1/admin/podcasts/{id}` | A show, as on its page. It holds the details, the feed address, the folder and the check state. It also holds `settings` and ABS's `default`, whether a check is waiting, and the episode list. |
| `PUT /api/v1/admin/podcasts/{id}/settings` | D32's four settings, all four required, and `feed_url` when the feed has moved. |
| `POST /api/v1/admin/podcasts/{id}/refresh` | "Refresh now". 202 with the job. |
| `POST /api/v1/admin/podcast-episodes/{id}/download` | "Download". 202 with the job. |

A library that isn't a podcasts library is a 400, and an unknown one
is a 404.

**Adding a show by its address.**

1. **The address** is trimmed. It must be an `http` or `https` URL
   with a host, at most 2048 characters. It is stored as typed.
2. **A duplicate** is refused with a 409 naming the show already there.
   A duplicate is the same address in the same library (POD1's
   uniqueness). Another podcasts library may hold the same feed.
3. **The feed is fetched and read at once**, with POD2's fetch and
   parser and POD2's limits (60 s, 64 MB, 200 only). If it fails, the
   add is refused with a 400 and nothing is stored, for example:
   - "That address can't be added: not an RSS feed (the document's
     root is \<html\>)."
   - "… the feed answered HTTP 404."
   - "… could not fetch the feed: could not connect."
4. **Stored with its first check.** A feed that reads is stored in one
   transaction together with its first check: the show as the feed
   describes it, its validators, `last_checked_at`, and a row per
   episode. A new show is therefore never empty, and never a row that
   fails every check. A feed without a title is named "Untitled
   podcast" (or, from OPML, after its outline).
5. **The new show** has ABS's defaults: auto-download off, hourly,
   keep all, 3 per check. Nothing is downloaded. As in POD3, the cutoff
   for "new" is this first check, so a show's back catalogue is never
   downloaded on its own. An episode is downloaded by hand, or the next
   new one arrives once auto-download is on.
6. **The folder** stays NULL until the first download, which names it
   as POD3 does (reading 2).

**OPML import.**

- **Reading the file.** The root must be `<opml>` with a `<body>`. Every
  `<outline>` with a non-blank `xmlUrl` is a feed, at any depth (apps
  nest them in folders), whatever its `type`. Its name is its `text`,
  else its `title`. A file that isn't OPML is refused with a 400, and
  so is an empty one. The body limit is the server's default, 2 MB.
- **Each feed** is added exactly as an add by address is: checked,
  fetched and read, then stored with its first check. Four are fetched
  at a time.
- **Skipped, never duplicated:**
  - a feed already in the library;
  - an address listed again in the same file (the first one counts).
- **The report** has the feed count, how many were added, skipped and
  not added, and one line per feed in the file's order. Each line has
  the feed's name (its outline's name, else the stored title, else
  "Feed *n* in the file"), the outcome, the show's id when there is
  one, and why a feed was not added. It never includes an address.

**OPML export.**

- **The format.** An OPML 2.0 file named after the library (ASCII
  letters, digits and dashes, e.g. `Podcasts.opml`). There is one
  `<outline type="rss">` per show, sorted by title, with the title as
  `text` and `title` and the feed address as `xmlUrl`.
- **Its use.** This is how shows move to a new host until the bundle
  carries them (POD1's note). The importer reads the file back: the
  flow does exactly that round trip into a second library.
- **Addresses.** The export includes each feed's full address, private
  token and all, because a feed can't be re-added without it. The page
  says so.

**Refresh now.** "Refresh now" queues POD2's hook, a `refresh_podcasts`
job `{"podcast_id": …}`. It checks the show whatever its schedule.

- **Failures.** It counts toward the failures in a row like any other
  check, so three failed refreshes raise the Dashboard notice.
- **Downloads.** When the show's `auto_download` is on, it also
  downloads new episodes and applies retention (POD3).
- **A second click** while a check is waiting returns the waiting job
  instead of queueing another.

**Download by hand.** "Download" queues POD3's hook, a
`refresh_podcasts` job `{"episode_id": …}`. It downloads that one
episode, whatever the show's settings say.

- **Already downloaded.** An episode that already has a file is refused
  with a 409 "This episode is already downloaded.", and nothing is
  queued. The job leaves such an episode alone anyway.
- **A second click** returns the waiting job.
- **Failures.** A failed download is listed on the job as POD3 lists
  it, and the episode stays "not downloaded".

**Per-show settings (D32).** `PUT …/settings` takes the four settings,
checked before anything is stored:

- **`auto_download`** turns the download of new episodes and the
  scheduled check on together (POD1 reading 5). Turning it back on
  after the 24-failure rule turned it off is allowed (POD2 reading 13).
- **`check_schedule`** must be a five-field cron expression
  (`parlour_jobs::cron`, UTC) that fires within the next five years.
  Its white space is folded.
  - **Refused:** an unreadable one (`every hour`, `@hourly`, four or six
    fields, `61 * * * *`), with "The check schedule can't be read: …".
    This is POD2 reading 4's promise: it is no longer only logged and
    run hourly.
  - **Also refused:** one that never fires (`0 0 31 2 *`), with "The
    check schedule never fires."
- **`max_new_episodes_per_check`** and **`max_episodes_to_keep`** must
  each be 0 to 100 000. 0 means no cap and keep all, as before.
- **`feed_url`** is the address the feed has moved to (D182). It is
  checked and read at once, as an add's is, and stored with a first
  check. The episodes the feed there lists are matched to the show's
  own, so they keep their places and files.
  - **Refused with a 400:** what an add refuses, and a feed that lists
    none of the show's episodes, because it is another show's.
  - **Refused with a 409:** an address another show in the library has.
- **Refused edits.** An unknown field is refused (422), and a refused
  edit changes nothing.
- **What the edit changes.** `updated_at` moves only when a value
  changes. The next scheduled tick reads the new schedule, and the next
  check reads the new limits.

**The pages.**

- **Server → Podcasts** (`/admin/podcasts`, in the Server sidebar):
  - **Choosing a library.** With several podcasts libraries, a picker
    chooses one (`?library=`). With none, the page says how to make
    one: a library of kind Podcasts whose folder is a writable folder
    kept for Parlour, never a media folder.
  - **The table.** It lists the shows, with episodes downloaded / total,
    last check, status (OK, not checked yet, or failing with the count
    and the last error), and auto-download and its schedule. Each show
    has "Manage" and "Refresh now".
  - **Below the table.** The "Add a show" form, and the OPML import (a
    file picker) and "Export OPML" link. The import's report is shown
    as a table that links to each added or existing show.
- **A show's page** (`/admin/podcasts/{id}`):
  - **Feed checks.** Last checked, failing (count and last error),
    scheduled checks on/off, and "Refresh now". The button reads
    "Check queued…" while one waits.
  - **Settings.** The four settings with their meanings, the feed's
    address (admins only), "Save settings" and "Back to the defaults",
    which leaves the address.
  - **Details.** Folder (or "named at the first download"), type,
    language, genres, explicit, and when it was added.
  - **Episodes.** The episode list:
    - **Order.** A serial show's list runs oldest first, and an
      episodic one's newest first. Undated episodes come last.
    - **Columns.** Title with season/episode and trailer/bonus,
      published, length, and downloaded (date and size), "Queued…" or
      a "Download" button.
  - **Polling.** While a check or a download waits, the page looks
    again every 2 s (for at most ten minutes), so the result appears
    without a reload.
- **The Dashboard notice.** The failing-feed notice
  (`podcast_feed_failing`) now links to its show's page ("Open the
  show"), from the `podcast_id` in its detail. POD2 left it with no
  link.

**The feed address stays out of sight.**

- **Where it never appears:** in an add's or an import's error, in the
  import report, in the log, in a job (payload, errors or result) or in
  a notice. This covers both the flow test and the browser check.
- **Where admins see it:** on the show's page and in the OPML export.
- **Why the import isn't a job:** a job's payload is shown on the Jobs
  page and in its API, so the import runs in the request instead
  (reading 3).

**Not built here.**

- **Removing a show**, and what removing does to its downloaded files
  (ABS asks).
- **Rewriting a feed's address** after a permanent redirect (POD2
  reading 10). *An admin can give the new one since D182.*
- **Editing a show's title.**
- **Showing artwork or descriptions.**
- **Directory search.** That is POD7. *Built in POD7 ("Directory
  search (POD7)").*
- **The library's finish rule for episodes.** That is POD5 (reading
  10).

#### Readings made in POD4 — for the owner's veto

1. **An add fetches and checks the feed in the request, and stores the
   show with that first check.**
   - *Not a job:* it is neither queued as a `{"podcast_id"}` job nor
     stored first and checked later.
   - *Why:* validating at input needs the fetch anyway, so one fetch
     both refuses a non-feed and fills the show. A new show is never an
     empty row, and never a row that fails every check. ABS also reads
     the feed when a show is added.
   - *Cost:* the admin waits for the fetch, up to 60 s for a slow host.
2. **A show's folder is named at its first download, as POD3 does, not
   when it is added (ABS does it at add).**
   - *Why:*
     - ABS fixes the folder at add because its add form has the admin
       choose the folder. Parlour has no such choice: the store is the
       library's.
     - Adding needn't touch the disk, so shows can be listed before
       the store is mounted or while it is full. A show nobody
       downloads from (auto-download is off by default) leaves no
       empty folder.
     - There is one naming path, POD3's, with its clash rules and
       overlap guard.
   - *If vetoed:* `podcast_download::show_folder` is called at add.
3. **OPML import runs in the request, four feeds at a time, not as a
   job.**
   - *Why:* a job's payload and errors are shown on the Jobs page and in
     its API, and an import's input is a list of addresses that may hold
     tokens. In the request, nothing but the report leaves, and the
     report names feeds only.
   - *Cost:* a long file holds the request open. Ten feeds on good
     hosts take a few seconds, while a hundred dead hosts take minutes.
     ABS runs its import as a background task.
   - *If vetoed:* a job that reads the file from the cache folder, never
     from its payload.
4. **What counts as a feed in OPML.**
   - Every `outline` with an `xmlUrl`, at any depth, whatever its
     `type`. The name is `text`, else `title`.
   - Repeats in the file: the first counts. There is no cap on the
     number of feeds, and the file limit is 2 MB.
   - The export is OPML 2.0, `type="rss"`, with `text`, `title` and
     `xmlUrl`, sorted by title.
5. **A feed's address is stored as typed (trimmed), and duplicates are
   exact matches.**
   - Only `http`/`https`, at most 2048 characters.
   - It is not normalised, so `HTTPS://Host/feed` and
     `https://host/feed` would be two shows. Normalising could change a
     token's encoding, and ABS stores the address as given too.
6. **Admins see the feed address; nobody else, and no error, ever
   does.**
   - It is on the show page (with a note that it may hold a token) and
     in the OPML export, which is useless without it. ABS shows it to
     admins.
   - *If vetoed:* the page masks the query string.
7. **Settings checks.**
   - *The schedule:* a five-field cron that fires within five years,
     with its white space folded. Every-minute schedules are allowed,
     as ABS allows them.
   - *The limits:* 0–100 000. ABS has no upper bound, and this one only
     catches typos.
   - *The edit:* all four settings in one PUT, as AB11's settings are.
8. **A show's title and sort title can't be edited here.**
   - *Why:* every successful check rewrites them from the feed (POD2
     reading 6), so an edit would last until the next check. Nothing on
     the management page needs it.
   - *If wanted:* a "keep my title" flag is a migration, plus one
     condition in the check.
9. **A second click doesn't queue a second job.**
   - "Refresh now" and "Download" return the job already waiting for
     the same show or episode, if there is one. A job that is already
     running doesn't count, so a refresh after it starts queues a new
     one.
   - Downloading an episode that has a file is a 409, not a queued job
     that does nothing.
10. **The podcasts library's finish rule is POD5's, not POD4's.**
    - AB11's `…/audiobook-settings` still accepts audiobooks libraries
      only. Nothing writes episode progress until POD5's API, so
      widening it now would edit a rule nothing reads.
    - The rule applies with ABS's default (10 s) when POD5 starts
      writing progress. POD5 widens the settings route, or adds a
      podcasts twin, with the API that uses it.
11. **Left out of POD4:** removing a show, rewriting an address after a
    permanent redirect (by hand since D182), artwork and descriptions.
    - *Removing a show:* it isn't in POD4's line. ABS asks whether to
      delete the files too, and that is the owner's call when the
      feature is wanted.
    - *Artwork:* it isn't hot-linked from the publisher, because that
      would hand every admin's address to the publisher. Caching it is
      POD6's, with the listener pages. *POD6 (2026-11-27): cached at
      each check and after an add ("Web pages and player (POD6)").*
    - *Descriptions:* they are the feed's HTML, which POD6 shows
      safely. *POD6: through an allowlist sanitiser in the page.*
12. **Admins manage every podcasts library, whatever their profile's
    grants.** This is the Server area's existing rule (Server → Library
    lists every library). The grant path (POD1's join through
    `library_access`) is for the listener API and pages, POD5/POD6.
13. **Episode order on the show page:** a serial show's runs oldest
    first and an episodic one's newest first. Undated episodes come
    last, and the guid breaks ties. This is what podcast apps do, and
    POD1 reading 12 kept `podcast_type` for it.

### Native API (POD5, built 2026-11-27)

POD5 is the listener side of podcasts: the API a profile's player (the
web UI in POD6, the apps in Phase 12) uses to list shows and episodes,
stream an episode, and keep its progress and listening sessions. Admin
management stays where POD4 put it, under `/api/v1/admin/`.

Two owner decisions of 2026-11-27 bind it:

- **D32, amended:** an episode that is **not** downloaded streams by
  redirecting to its enclosure. The owner accepted the consequences:
  - a paid feed's tokenised enclosure URL reaches every listener with
    access, through the redirect;
  - the publisher sees each such listener's IP;
  - a redirected stream gets no AB10 audio plan.
- **D41:** a per-profile "explicit content" flag, on by default, that
  only an admin sets.

The code:

- `crates/server/src/podcast_api.rs` holds the listener routes.
- `playback.rs` gains the episode AAC fallback, and the reports gain
  `episode_id`.
- `listening.rs` gains `Target::Episode`.
- `book_settings.rs` gains the podcasts twin.
- `profiles.rs` gains the admin D41 routes.

One migration, `20261204000000_pod5_explicit_episode_sessions.sql`, adds
`profiles.allow_explicit` and `listening_sessions.episode_id`. The
timestamp is an ordering key only; it was written on 2026-11-27. The
flow `crates/server/tests/podcast_api_flow.rs` runs all of it on a
fresh database, against a local stub feed and enclosure host, with real
ffmpeg/ffprobe.

Audiobookshelf's behaviour cited here (its per-user explicit
permission, its OPML export) is from general knowledge of ABS. It was
not re-checked against ABS's source in this run. Nothing was copied.

**Who sees what.** A profile reaches a show only through its
`library_access` grant on the show's podcasts library (D31, POD1's
join). It reaches an explicit show (`podcasts.explicit`, from the
feed's `itunes:explicit`) only while its `allow_explicit` is on (D41).
Anything it can't reach answers 404, the same not-found as a show that
doesn't exist. That covers:

- the show and its episodes;
- an episode's stream and AAC copy;
- its progress, read or written;
- a playback report naming the episode.

A stream token proves *who* asks. The grant and the flag are checked
again on every stream request, so taking either away stops playback at
once (reading 2).

**The API.**

| Route | What |
|---|---|
| `GET /api/v1/podcasts?library_id=&q=` | The shows the profile can reach, by sort title; `q` matches title or author. For each: the show as its feed describes it (title, author, description, language, `explicit`, `podcast_type`, genres), its last check, episodes, downloaded, newest episode date, and this profile's finished and in-progress counts. |
| `GET /api/v1/podcasts/{id}?client=` | One show and its episode list. A serial show's runs oldest first, every other show's newest first, undated last (POD4 reading 13). Each episode is as below. |
| `GET /api/v1/podcast-episodes/{id}?client=` | One episode, with its show's title. With a client that needs the AAC copy, it starts making the copy now, as the book detail does for its resume track. |
| `GET /api/v1/podcast-episodes/{id}/stream` | A downloaded episode's file with HTTP Range. An episode not downloaded is a **302 to its enclosure**. |
| `GET /api/v1/podcast-episodes/{id}/aac.m4a` | AB10's AAC-in-MP4 copy of a downloaded episode, with Range. It answers 503 + `Retry-After` while the copy is made. |
| `GET\|PUT\|DELETE /api/v1/podcast-episodes/{id}/progress` | This profile's progress on the episode (below). |
| `GET /api/v1/podcasts/opml?library_id=` | The reachable shows as OPML 2.0. **Admins only** (reading 10). |
| `GET\|PUT /api/v1/admin/libraries/{id}/podcast-settings` | A podcasts library's finish rule (below). |
| `GET /api/v1/admin/profiles`, `PUT /api/v1/admin/profiles/{id}/explicit` | Every profile with its D41 flag, and setting it (`{"allow_explicit": bool}`). |

The stream and AAC routes are authorised like a book track's: a stream
token (6 h, HMAC) for that episode, or a signed-in session. Without
either they answer 401, before saying whether the episode exists.

**An episode, as a listener sees it.** Each episode carries:

- the feed's fields (title, subtitle, description, published, season,
  episode number, type);
- `duration_ms`, the feed's length, and `length_ms`, the length
  progress uses: the download's, else the feed's;
- `downloaded`, with the download's date, size, length, container and
  codec;
- `stream_url` (tokenised) and `delivery`, one of:
  - `file`: the download;
  - `aac`: its AAC copy;
  - `enclosure`: the stream route, which redirects to the publisher;
- `content_type`: for an enclosure, the type the feed announces;
- `plan`, with `?client=` (AB10's profiles), for a downloaded episode
  only;
- this profile's `progress`, in the book's shape.

No answer body carries the feed's address, the enclosure's, the
chapter or transcript links, or the publisher's artwork address
(reading 12).

**Streaming (D32 as amended).**

- **Downloaded:** the file in the podcast store, with Range, typed by
  its extension. A `?client=` the file doesn't suit gets
  `delivery: aac` and the AAC route. That is AB10's fallback, widened
  from `kind = 'audiobook'` to downloaded episodes (reading 4).
- **Not downloaded:** `302 Found` with:
  - `Location` set to the enclosure URL;
  - `Cache-Control: no-store`;
  - `Referrer-Policy: no-referrer`;
  - no body.

  Only an absolute `http`/`https` enclosure is followed. Anything else
  is a 404 with a plain message that never repeats the address. The
  redirect's `Location` is the one place the enclosure URL leaves the
  server. It is not in any JSON answer, error, log line, job, notice or
  Activity line. The flow checks the answers and the jobs, notices,
  Activity and sessions tables for the fixture token.
- **Admin stop.** An admin's stop on Now Playing revokes the episode's
  stream token, so the next request is refused (401). A player that has
  already followed a redirect holds the publisher's address, and that
  can't be stopped (reading 3).

**Progress.** Progress is AB11's rules, unchanged: the same pure
`apply_write`, upserted into `book_progress` on `(profile_id,
episode_id)` (POD1).

- **The length** is the download's `file_duration_ms`, else the feed's
  `duration_ms`. With neither, a position isn't clamped and never
  finishes the episode, as for a book of unknown length.
- **The finish rule** is the podcasts library's own
  `finish_remaining_seconds` / `finish_percent`, with ABS's 10 s by
  default.
- **The writes:**
  - A position is clamped to the length and stamps
    `last_listened_at`. A position within the rule finishes the
    episode, and a finished episode moved back before it is unfinished.
  - `finished: true` marks it finished, and `finished: false` on a
    finished episode puts the position back to 0.
  - A move of the position clears `hidden`.
  - `client_updated_at` is stored as sent (else the server's time). The
    last write to arrive wins.
- **Undownloaded episodes** take every write, with the feed's length
  (reading 5).
- **Not in the book sync.** Episode rows never appear in
  `GET /api/v1/audiobooks/progress`, and there is no episode bulk sync
  yet (reading 11).

**The finish rule (POD4 reading 10).** `GET|PUT
/api/v1/admin/libraries/{id}/podcast-settings` takes
`{"finish_remaining_seconds", "finish_percent"}`:

- the same columns and checks as AB11's (0–86 400 s, 0 = off; 1–100 %
  or null = off);
- a podcasts library only (any other kind is a 400, and
  `…/audiobook-settings` still refuses a podcasts library);
- an unknown field is refused (422);
- the next progress write reads it.

It is a twin rather than a widened route (reading 7). It is edited on
Server → Podcasts, under "When an episode counts as finished".

**Listening sessions (AB8, widened).**

- **The column.** `listening_sessions` gains `episode_id` beside
  `item_id`, exactly one set (`listening_sessions_one_target_check`),
  deleted with the episode.
- **The reports.** The player uses the same
  `POST /api/v1/playback/{start,progress,stopped}` with `episode_id`
  instead of `item_id`. Sending both, or neither, is a 400. Every AB8
  rule holds:
  - a new start replaces the profile's open session on the episode;
  - listening time is the player's measure, capped by the clock;
  - an hour's silence closes a session;
  - a report on a closed session opens a fresh one;
  - an admin stop answers the next report 409.
- **Where an episode's session shows:**
  - **Now Playing** shows it under its show (kind `podcast_episode`,
    the show where a series would be). It links to Server → Podcasts
    until POD6's pages exist. *POD6: it links to the episode's page,
    with the show's artwork.*
  - **Activity.** Its closed line reads "*user* listened to *Show ·
    Episode* for …". The `episode_id` and `podcast_id` are in the
    detail, with no item link, because an episode isn't a catalog item.
  - **The profile's history** (`/api/v1/listening/sessions`) gains
    `episode_id`, `podcast_id` and `show_title`. `item_id` is null for
    an episode.
  - **The stats' totals and days** count episodes. The per-book list
    stays books (reading 8).

**D41 in the UI.** Server → Users gains a **Profiles** table: each
account's profiles, with an "Explicit podcasts" checkbox (Allowed /
Hidden) and a note on what it does.

- **Who.** Only an admin can change the flag. A profile's own
  `PATCH /api/v1/profiles/{id}` ignores it.
- **Activity.** Each change writes a `profile.explicit_changed` line.
- **While off:** progress rows on explicit episodes are kept, only
  unreachable. Turned back on, they return.
- **Also covered:** the history, the stats and the admin's OPML export
  follow the flag.

**The bundle.** It is unchanged at format v1:

- `profiles.allow_explicit` is *left out* (`coverage.rs`). An imported
  profile starts with the default (on). Its bundle home is the
  format-v2 step (D40). *Review/fix loop, 2026-12-02: it travels in
  format v2 as `profiles[].allow_explicit`.*
- `listening_sessions` stays *Proposed*, and its new `episode_id` goes
  with it (**D36 is still open**).
- Episode progress stays inside `book_progress`'s open proposal.

**Not built here.**

- The listener pages and player (POD6). *Built in POD6.*
- Show artwork (POD6 caches it; POD4 reading 11). *Built in POD6.*
- Directory search (POD7). *Built in POD7.*
- Bookmarks, playlists and collections (D35, CL2/POD phases).
  *Built in POD8 ("Playlists, collections and bookmarks (POD8)").*
- A bulk episode progress sync (CL2).
- Removing a show.
- Enforcing `library_access.max_rating` (reading 14).

#### Readings made in POD5 — for the owner's veto

1. **Route names: `/api/v1/podcasts` and
   `/api/v1/podcast-episodes/{id}`.**
   - *Not* the sketch's bare `/episodes`: `episode` already names a
     TV episode (`media_items.kind`), and POD4's admin routes say
     `podcast-episodes`.
   - The list takes `library_id` like `/api/v1/audiobooks`. Adding a
     show stays admin-only under `/api/v1/admin/` (D31), so there is
     no listener `POST /podcasts`.
2. **A stream token is not enough on its own: the grant and D41's flag
   are checked again on every stream request.**
   - *Books differ:* there a valid token alone streams for its 6 h.
   - *Why:* D41 says an explicit episode's stream is a 404 once the
     flag is off, and a token minted while it was on must not keep
     playing. Taking a grant away works the same way.
   - *Cost:* one indexed query per Range request.
3. **The redirect.**
   - *The status:* `302`, not 301/308, because it must never be cached
     as permanent: the episode may be downloaded later and then
     streams from Parlour.
   - *The headers:* `no-store`, and `no-referrer` so the publisher
     isn't told Parlour's address.
   - *What is followed:* only absolute http(s) addresses.
   - *What an admin stop can do:* it refuses the next redirect but
     can't take back one already followed. There is no channel to the
     client (UI3's stop is server-side only).
   - *Logging:* the request log (tower-http) records request paths,
     not response headers, so `Location` is not logged.
4. **AB10's fallback for episodes is a route of its own**
   (`…/podcast-episodes/{id}/aac.m4a`), on the same cached-ffmpeg
   runner.
   - *The stamp:* the download's size and `downloaded_at`, so a
     re-download after retention makes a new copy.
   - *Channels:* POD3 doesn't store the episode's channel count, so
     the copy keeps the source's channels at 128 kb/s, where a book's
     uses 64 kb/s per channel.
   - *After retention:* once retention removes the file, the route is
     a 404. The kept copy stays in the cache folder, as a book's does.
   - *Undownloaded episodes:* no plan and no fallback. That is D32's
     accepted cost.
5. **An undownloaded episode takes every progress write, mark-finished
   included, against the feed's length.**
   - *Why:* POD1 reading 9 left this to POD5. Since D32's amendment,
     such an episode plays through the redirect, so its position has
     to be writable like any other. Refusing a mark-finished on it
     would leave a played episode unmarkable.
   - *With no length at all:* nothing is clamped and nothing
     auto-finishes. A by-hand finish still works.
6. **`apply_write` is used as AB11 built it.**
   - *What it does:* a move of the position clears `hidden`, and
     un-finishing clears it too (that moves the position to 0).
     Finishing alone (`finished: true` with no move) keeps it, as
     AB11's tests pin.
   - *The wording:* POD1's and the brief's "a write that changes the
     position or the finished flag clears `hidden`" says slightly more
     than the code does. POD5 follows the code rather than change
     AB11's rule for books too.
7. **The finish rule is a twin, `…/podcast-settings`, not a widened
   `…/audiobook-settings`.**
   - *Why:* the audiobook route's body requires `parse_subtitles`,
     which means nothing for a feed. Widening it would either make
     podcasts send a dead field or make a required field optional for
     books.
   - *What's shared:* both write the same `libraries` columns with the
     same checks. The form sits on Server → Podcasts, where an admin
     manages the library.
8. **Listening sessions are widened, with a migration, not deferred.**
   - *Why:* ABS keeps podcast listening sessions like book ones (D29),
     and without one an episode's listen would leave no history, stats
     or Now Playing line.
   - *What the stats count:* their totals and days count episodes, and
     the per-book list stays books. A per-show list is POD6's, if its
     screen wants one. *POD6: added (`shows` in the stats, POD6
     reading 5).*
   - *Activity:* an episode's line has no item link (Activity's item
     link is to `media_items`) and names the episode in its detail.
9. **D41 as built.**
   - *Show-level only:* POD1 keeps no per-episode explicit flag (a
     feed's item-level `itunes:explicit` isn't stored), so an episode
     follows its show.
   - *Who sets it:* only admins, through new admin routes. ABS sets
     its permission on the user, and Parlour's unit is the profile
     (D29), so a kids' profile under a parent's account can differ.
   - *While off:* progress is kept, only hidden.
   - *Activity:* a change is logged in it.
10. **OPML: export only, and admins only.**
    - *Export only:* import stays POD4's admin import, because only
      admins add shows (D31).
    - *Admins only:* an OPML file is nothing without each feed's
      address, and POD4 reading 6 keeps those addresses (a paid feed's
      token) to admins. D32's amendment exposes *enclosure* addresses
      through the redirect, not feed addresses. A non-admin gets the
      admin surface's 404.
    - *What it lists:* unlike POD4's library export, this one follows
      the admin's own profile (its grants and D41's flag).
    - *If the owner wants listeners to export:* it is one extractor
      change, and the owner should know it hands out feed addresses.
11. **No bulk episode progress sync (`?since=`).**
    - *What exists:* the book sync stays books only, and per-episode
      GET is enough for Phase 11's "resumes on another client".
    - *Why not here:* the combined books-and-episodes sync is CL2's
      ("the sync endpoint"), and a second one-off endpoint now would be
      replaced there.
12. **What a listener's answers leave out.**
    - *Addresses:* the feed's and the enclosure's, both possibly
      tokenised.
    - *Links:* the Podcasting 2.0 chapter and transcript links, which
      are publisher addresses too. Showing transcripts is deferred
      (D35), and chapters are POD6's to fetch server-side if its player
      wants them. *POD6: read server-side by a route of their own, only
      start times and titles sent (POD6 reading 4).*
    - *Artwork:* POD4 reading 11 keeps it from being hot-linked, and
      caching it is POD6's. *POD6: `artwork_url`, Parlour's own route.*
    - *Descriptions:* they are passed as the feed gives them (HTML),
      for POD6 to show safely. *POD6: sanitised in the page (POD6
      reading 6).*
13. **Shows sort by sort title, and `q` matches title or author**, as
    the book list does for books. The episode order is POD4 reading
    13's.
14. **Known gap, not POD5's: `library_access.max_rating` is stored but
    enforced nowhere.**
    - It is written by `grant_access` (`libraries.rs`, "will enforce in
      1.3+"), yet TODO A6 is checked "enforced in SQL", and no query
      reads it.
    - POD5's run 1 found this, and D41 replaced the idea of tying
      explicit shows to it. Building the enforcement is outside POD5;
      it is noted for the review and fix loop.

### Web pages and player (POD6, built 2026-11-27)

POD6 is the listener's web UI for podcasts: a podcasts library's list
of shows, a show's page with its episode list, and an episode's page
with AB5's player. It is built on POD5's listener API. Three server
additions serve it:

- the show's artwork, cached by Parlour (POD4 reading 11);
- an episode's chapters, read server-side (POD5 reading 12);
- a per-show listening list in the stats (POD5 reading 8).

Two owner decisions bind it, as they bound POD5:

- **D32, amended:** an undownloaded episode plays through the redirect
  to its enclosure.
- **D41:** a profile with the explicit flag off never sees an explicit
  show.

There is **no migration**. `podcasts.image_path` is POD1's column,
filled here for the first time. The bundle stays at format v1. The
flow `crates/server/tests/podcast_pages_flow.rs` runs the server side
on a fresh database, against a local stub feed, artwork and chapter
host, with real ffmpeg/ffprobe and a throwaway artwork cache. The pages
and the player were checked in headless Chromium against a private
instance of this branch (below).

Audiobookshelf's and Overcast's behaviour cited here is from
`UI-AUDIO-REFERENCE.md` and general knowledge, behaviour only; nothing
was copied.

**The code:**

- `parlour_catalog::podcast_artwork` caches a show's artwork.
- `parlour_catalog::podcast_chapters` reads the JSON chapter list and
  a download's own chapter marks.
- `podcast_api.rs` gains the artwork and chapters routes, plus
  `artwork_url` on shows and episodes.
- `podcasts.rs` runs the artwork step after each check, and after an
  admin's add or OPML import.
- `listening.rs` gains the per-show stats and history artwork.
- `playback.rs` gains the show and artwork on Now Playing.
- `discover.rs` counts a podcasts library's shows for its Home tile.

**The pages:**

- `web/src/lib/PodcastShelf.svelte`: a podcasts library's view at
  `/library/{id}`.
- `web/src/routes/podcast/[id]`: the show page.
- `web/src/routes/episode/[id]`: the episode page and its player.
- `web/src/lib/feedHtml.ts`: the description sanitiser.
- `ShowArt.svelte` and `EpisodeMark.svelte`: the artwork tile and the
  episode-state mark.

**Who sees what (D31, D41).** Every page reads POD5's listener API, so
a profile sees only the shows its grant reaches. With D41's flag off it
sees no explicit show anywhere:

- **The shows list:** not listed, and not found by the filter (POD5's
  `q`).
- **Counts:** not counted on the Home library tile (reading 11).
- **Listening:** not in the stats or the history.
- **Its artwork and chapters:** 404.
- **Its show and episode pages:** "Not found", worded exactly as for a
  show that doesn't exist. Nothing of the show is on the page.

Shows and episodes are not in the global search (reading 14).

**The shows list** (`/library/{id}` for a podcasts library;
UI-AUDIO-REFERENCE §4.4 "Shows list").

- **The cards.** One card per show, by sort title. Each card has:
  - the artwork, else an initial tile;
  - the title, on two lines;
  - the author, in small capitals;
  - the episode count, and this profile's "in progress" and "played"
    counts.
- **The filter.** A box that filters by title or author on the
  server.
- **Current / All.** A switch: "current" shows are those with an
  episode this profile hasn't finished (reading 10). An empty library
  points admins to Server → Podcasts.

**The show page** (`/podcast/{id}`).

- **The header:**
  - the artwork;
  - the title and author;
  - the episode count, "Serial" for a serial show, the genres and the
    language;
  - an "Explicit" badge, which only a profile allowed explicit content
    can ever see;
  - this profile's played / in-progress counts;
  - the feed's description, shown safely (below) and folded when long;
  - for admins, a link to Server → Podcasts' page for the show.
- **The episode list.** The order is POD5's: a serial show runs oldest
  first, any other newest first. The list is shown 50 at a time.
- **Each row** has:
  - this profile's state (reading 7): a dot for new, a progress ring
    for part-played, a check for played;
  - the title, which links to the episode page;
  - the date, and the length, or for a part-played episode the time
    left;
  - the season, episode number and type (trailer / bonus);
  - a one-line summary;
  - an undownloaded episode's note: "Not downloaded to Parlour — plays
    from the publisher."
- **The buttons:**
  - **Play** (Resume for a part-played episode) opens the episode page
    and starts it.
  - **Mark as played** or **Mark as unplayed** writes progress through
    POD5. Unplaying by hand goes back to 0 (AB11).
  - For admins on an undownloaded episode, **Download** queues POD4's
    `{"episode_id"}` hook. The row says the download is queued, and
    the page looks again every 3 s until the file is in.

**The episode page and player** (`/episode/{id}`;
UI-AUDIO-REFERENCE §4.4 "Player"). It is AB5's book player, for one
episode.

- **The header:**
  - the show's name in small capitals, linking to the show;
  - the title, date, length, and season and episode;
  - this profile's state;
  - for an undownloaded episode, "plays straight from the publisher's
    server";
  - for admins, "Download to Parlour".
- **The player** (UI-AUDIO-REFERENCE C3–C5, C7):
  - The current chapter's title (else the episode's) sits over an
    episode-wide scrubber, with "Next chapter" beside it.
  - Elapsed and remaining time sit under the scrubber.
  - The transport is back 15 s, play / pause, forward 30 s.
  - Under it: Mark as played or unplayed, and Start over.
- **Below the player:**
  - the chapters, each with a check once played; the current one is
    filled to the playhead and shows the time left in it, and a click
    plays from it;
  - the show notes, shown safely.
- **Where the audio comes from** is POD5's `delivery` for the `web`
  profile:
  - `file` streams the download with Range.
  - `aac` waits for AB10's AAC copy, which answers 503 until it is
    made. The page says it is converting and why, exactly as the book
    page does.
  - `enclosure` sets the `<audio>` to the stream route, which
    redirects to the publisher (D32 as amended). The page says so.
    Because the redirect carries `Referrer-Policy: no-referrer`, the
    publisher's request has no Referer. If the publisher's copy can't
    be played, the page says the publisher's server may be down.
- **Progress** follows AB11's rules through POD5's routes, exactly as
  the book page writes it:
  - every 15 s while playing, on pause, on a seek, and with
    `keepalive` when the page goes away;
  - only once the page has played, so opening an episode changes
    nothing;
  - each write carries `client_updated_at`;
  - the audio's end writes `finished: true`.
- **The length** is the one the browser measures once it knows it;
  until then it is POD5's `length_ms` (the download's, else the
  feed's).
- **Listening sessions** use AB8's reports, widened by POD5, with
  `episode_id`:
  - the first play opens one;
  - a report goes every 15 s while the page is open;
  - the end, or leaving the page, closes it;
  - an admin's stop (409) pauses the player and says why.
- **`?play=1`** (from a row's Play) starts the episode once it has
  loaded.

**Show artwork (POD4 reading 11).** A page never loads the publisher's
artwork address. That address is the publisher's (it would hand them
every listener's IP), and a paid feed's may hold its token.

- **The copy.** The server fetches the image into the artwork cache,
  `PARLOUR_ARTWORK_DIR/podcasts/<show>/cover-<key>.<ext>`, and records
  it in `podcasts.image_path`.
  - `<key>` is the first 16 hex digits of the address's SHA-256, so it
    says nothing of the address.
  - Only a JPEG, PNG, WebP or GIF is kept, recognised by its first
    bytes, at most 20 MB. Anything else is refused, an SVG or an HTML
    error page included, because the copy is served from Parlour's own
    origin.
- **When** (reading 1):
  - after every check of the show, scheduled or "refresh now", in the
    `refresh_podcasts` job;
  - in the background, right after an admin adds the show by URL or
    by OPML import.

  A copy already made for the feed's current address is left alone,
  so a check costs nothing once the image is cached.
- **When the feed changes it:**
  - **A new address** gets a new copy at the next check, and the old
    file is removed.
  - **No artwork any more:** the copy is removed and `image_path`
    cleared.
  - **A fetch that fails** keeps the older copy. It is listed on the
    job as "*Show*: the artwork wasn't cached (*reason*)", by title,
    never by address (`without_url`). It doesn't fail the job. The
    job's result gains `artwork: {cached, failed}`.
- **Serving.** `GET /api/v1/podcasts/{id}/artwork` serves the copy:
  - to a signed-in profile that can reach the show (its grant and
    D41's flag); anyone else gets 404, and no sign-in gets 401;
  - typed by its extension, with `X-Content-Type-Options: nosniff`
    and `Cache-Control: private, max-age=604800`;
  - with no copy, 404.

  Shows, episodes, Now Playing, the history and the stats carry
  `artwork_url` (`…/artwork?v=<key>`, so a new copy is a new address),
  or null. A page shows an initial tile when it is null or the image
  fails, as the book pages do.

**Descriptions (POD5 reading 12).** Show and episode descriptions are
the feed's HTML, written by whoever publishes the feed. The pages never
insert it as it comes (`web/src/lib/feedHtml.ts`, reading 6):

- **How.** It is read into an inert document (`DOMParser`: no script
  runs and nothing is fetched) and written out again from an
  allowlist.
- **Kept:** paragraphs, line breaks, lists, quotes, bold, italic,
  underline and code. Headings become bold paragraphs.
- **Links:** only absolute `http`, `https` and `mailto` addresses.
  They open in a new tab with `rel="noopener noreferrer nofollow"`.
  Any other link (e.g. `javascript:`) keeps its text and loses the
  link.
- **Dropped with their contents:** scripts, styles, frames, forms,
  media and **images**. An image would hot-link the publisher.
- **Unwrapped:** every other element keeps its text and loses the
  element.
- **Attributes:** none survives except a link's checked `href`.
- **Plain text:** a description with no markup is escaped, and its
  line breaks are kept. A row's one-line summary is the same text,
  stripped of markup.

**Chapters (POD5 reading 12; reading 4).**
`GET /api/v1/podcast-episodes/{id}/chapters` returns
`{source, chapters: [{start_ms, title}], error}`. It is read
server-side when the player asks:

1. **The download's own chapter marks** (ID3 `CHAP`, MP4 chapters,
   read with ffprobe), when it has titled ones. No publisher is asked.
   `source: "file"`.
2. **Else, the feed's Podcasting 2.0 chapter list**
   (`podcast:chapters`, `chapters_url`), fetched now from the
   publisher, and read as JSON. `source: "feed"`.
   - **Limits:** 15 s and 1 MB.
   - **What is kept:** only `startTime` and `title`. A chapter's
     `img` and `url` are dropped, because both are publisher
     addresses. A `"toc": false` chapter is dropped too.
   - **The order:** by start time, the first of two at the same time
     kept, at most 1 000 chapters.
   - **When it fails:** the answer is an empty list and an `error` in
     plain words ("The publisher's chapter list couldn't be read: the
     chapter list answered HTTP 404."), never the address, so the
     player plays on without chapters.
3. **Neither:** `source: null`, no chapters.

The route answers 404 to a profile that can't reach the episode, as
POD5's routes do. Nothing is stored.

**Listening stats, history, Now Playing (reading 5).**

- **Stats.** `GET /api/v1/listening/stats` gains `shows`:
  - each show with this profile's listening time, sessions, distinct
    episodes and last listen, most listened first
    (UI-AUDIO-REFERENCE §4.4, "total time per show");
  - only shows the profile can reach (its grant, and D41's flag).

  Preferences → Listening shows it as "By show", under "By book".
- **History.** A profile's history and the admin's session list link
  an episode's session to its page, with the show's artwork.
- **Now Playing.** An episode's card links to the episode page
  (POD5's placeholder was Server → Podcasts) and shows the show's
  artwork. `/api/v1/admin/sessions` gains `podcast_id` and
  `artwork_url` (reading 12).

**Home (reading 11).** A podcasts library's Home tile counts the shows
the profile can reach ("2 shows"), D41's flag included. It used to
count the library's `media_items`, which for podcasts is always 0.

**The bundle.** It is unchanged at format v1:

- `podcasts` (and with it `image_path`) stays *left out*. A new host's
  first check of a show fetches its artwork again into the new host's
  own cache.
- `listening_sessions` and episode progress stay with **D36, still
  open**.

**Checked in a browser (2026-11-27).**

- **Why not the test instance.** The live test instance still runs a
  build from before POD1: its migrations stop at 2026-11-10 and it has
  no podcast tables. It wasn't redeployed, because that isn't this
  task's to do.
- **The setup.** The checks ran instead against a private instance of
  this branch on oryx's loopback:
  - its own throwaway Postgres;
  - a local stub host serving two feeds with tokenised addresses;
  - MP3, ALAC and PNG fixtures made with ffmpeg;
  - a Podcasting 2.0 chapter list;
  - a description with a `<script>`, an `<img onerror>`, an `onclick`
    and a `javascript:` link.
- **The run.** chrome-headless-shell 151 over CDP: **68 checks, 68
  passed**. They cover:
  - the shows list (order, artwork from Parlour, initial tile, filter,
    counts);
  - the show page (order, states, not-downloaded rows, admin Download,
    a safe description in which nothing injected ran);
  - the player on a download: play, ±seek, chapter tracking, pause
    saving the position, a chapter click, playing to the end marking
    it played;
  - an undownloaded episode playing through the redirect;
  - the ALAC download playing as its AAC copy;
  - the feed's chapter list;
  - Now Playing linking to the episode with the show's artwork;
  - the show page's ring, check and counts updating;
  - Mark played / unplayed;
  - a download landing;
  - Listening's "By show" and history links;
  - the Home tile;
  - a D41-off profile, which saw one show, found nothing by filtering
    and got "Not found" on the explicit show's pages.
- **What left Parlour.** The browser's only requests off Parlour's
  origin were the two redirected enclosures, both sent with no
  Referer. The stub host's log agrees. Artwork, chapter list and feeds
  were fetched by the server only, and the token never appeared in the
  server's log.

**Not built here:**

- **The persistent player bar** (UI-AUDIO-REFERENCE §4.2): a separate
  web task for books and episodes together (reading 8).
- **The podcast Home screen** (§4.4 "Home"): the episode cards and the
  Playlists row. Playlists are D35's, in CL2/POD phases. *POD8 put the
  profile's own playlists in a row on the podcasts library's page; the
  episode cards and the row's built-in views are still the podcast
  Home's (POD8 reading 13).*
- **Device settings:** speed, sleep timer and skip intervals (D35; the
  reference's C5/C6 defaults are used), and keyboard shortcuts.
- **Deferred (D35):** transcripts. *P2.0-2 built them.*
- **Later tasks:** the Up Next queue (POD8 / D35), directory search
  (POD7), and bookmarks (books only, D35). *POD7 built the search.
  POD8 built bookmarks, and playlists in place of a server-side queue,
  which D35 keeps on the device ("Playlists, collections and bookmarks
  (POD8)").*
- **Not stored:** episode artwork (POD1 reading 12 kept none).
- **Search:** shows and episodes in the global search (reading 14).
- **Still a gap:** `library_access.max_rating`, still enforced nowhere
  (POD5 reading 14).

#### Readings made in POD6 — for the owner's veto

1. **Artwork is cached when a show is checked (and right after an
   admin adds it), not when a page first asks for it.**
   - *Why:* a page view never makes the server reach out to a
     publisher, and a broken artwork address is tried once per check,
     not once per listener per page. The check already holds the
     address, and the job already lists per-show trouble.
   - *Cost:* a show added before POD6 gets its artwork at its next
     check. With auto-download off (the default), that is the next
     "Refresh now".
   - *If vetoed:* the artwork route fetches a missing copy on first
     request.
2. **The original image is kept and served as fetched, at most 20 MB,
   and only as JPEG, PNG, WebP or GIF.**
   - *Size:* Parlour has no image library, so there is no resizing.
     Feed artwork is commonly 1400–3000 px, and a list page downloads
     each once, then the browser keeps it for 7 days (versioned by
     `?v=<key>`).
   - *SVG is refused:* it can carry script, and the copy is served
     from Parlour's origin.
   - *If wanted:* a thumbnail size is a later task with an image
     dependency.
3. **A failed artwork fetch keeps the older copy, names the show on the
   job, and raises no notice.**
   - *Why:* artwork is cosmetic, unlike a failing feed (POD2's notice).
     It is tried again at the next check.
4. **Chapters are read server-side, per request: the download's own
   marks first, else the feed's JSON chapter list. Nothing is stored.**
   - *Why the download first:* it needs no publisher and is exactly
     the audio being played.
   - *Why the feed's list next:* it covers undownloaded episodes.
   - *Why not stored:* nothing in POD1 holds chapters (POD1 reading
     12), and storing them would be a migration for something read
     once per listen.
   - *Cost:* the publisher of an undownloaded episode with a chapter
     list sees Parlour's address (not the listener's) once per episode
     page opened, and a download is probed by ffprobe each time.
   - *Left out:* a chapter's image and link are dropped (publisher
     addresses), and so is `"toc": false`.
   - *If vetoed:* deferring chapters is removing the route and the
     list. Storing them is one table plus a step in the download.
5. **The stats gain a per-show list (POD5 reading 8 left it to POD6).**
   - UI-AUDIO-REFERENCE §4.4 asks for "total time per show and per
     book", and Overcast's stats (§2.8) are per show.
   - It follows D41's flag, as the totals do.
   - The book list stays books.
6. **Descriptions are sanitised in the page, from an allowlist, not on
   the server.**
   - *Why the page:* POD5 passes the feed's HTML as given (POD5
     reading 12), so a native client (Phase 12) must sanitise too. CL6
     should say so.
   - *What it drops:* images, because they would hot-link the
     publisher.
   - *If vetoed:* sanitising on the server (e.g. an HTML-sanitiser
     crate) changes POD5's answers, which is the owner's call for the
     API contract.
7. **An episode's state.**
   - *The states:*
     - **New:** at 0 and not finished, which includes one un-played
       by hand.
     - **In progress:** its position is past 0.
     - **Played:** finished.
   - *The ring:* the position over the length, the download's else the
     feed's. With no length known, a small sliver shows that it has
     started.
   - *Not checked:* ABS's and Overcast's exact "new" rules (Overcast
     also ages episodes).
8. **The player lives on the episode page, as AB5's does on the book
   page.**
   - Leaving the page stops playback (saving progress and closing the
     session).
   - UI-AUDIO-REFERENCE §4.2's persistent player bar is "a
     prerequisite web task" for books and episodes alike, not POD6's
     line.
   - A row's Play opens the episode page with `?play=1`.
9. **The controls are the reference's podcast defaults, with no
   settings.**
   - *What there is:* back 15 s and forward 30 s (C5), next chapter,
     and the chapter list below the player.
   - *Not built:* speed, a sleep timer and skip-interval settings.
     These are device settings (D35) and not in POD6's line. There are
     no keyboard shortcuts yet.
10. **Current / All on the shows list defaults to All.**
    - The choice is remembered per browser.
    - "Current" is a show with an episode this profile hasn't
      finished. Under D31 every show counts for every profile, so
      "All" is the honest default (UI-AUDIO-REFERENCE §4.4 notes the
      same limit).
11. **A podcasts library's Home tile counts the shows this profile
    can reach, D41 included.**
    - It used to count `media_items`, which was always 0 for podcasts.
    - Counting every show would leak an explicit show's existence to a
      profile with D41 off.
12. **Now Playing links an episode to the listener's episode page.**
    - That page is read with the admin's own active profile, so an
      admin whose profile can't reach the show sees "Not found" there.
    - Server → Podcasts stays the admin's management view of any show.
    - The card's artwork follows the same rule, and falls back to the
      initial tile.
13. **An admin's Download on the episode page doesn't swap the source
    of an episode that is playing.**
    - It keeps playing from the publisher, and the page says to open
      it again to play Parlour's copy.
    - *Why:* a mid-play swap would reload the audio and move the
      playhead.
14. **Shows and episodes are not in the global search.**
    - They are not `media_items` (POD1 reading 1), and the search runs
      over the catalog.
    - The shows list's filter (POD5's `q`) is their search for now.
    - *If wanted:* adding them is a search-side change that must apply
      the grant and D41's flag.
15. **A show's page lists 50 episodes at a time, with "Show more".**
    The API sends the whole list (POD5), and a long-running show can
    have more than a thousand episodes.

### Directory search (POD7, built 2026-11-27)

POD7 is the third way an admin adds a show, beside POD4's add by
address and OPML import: an admin searches **Apple's podcast directory**
(the iTunes Search API, which needs no key) and adds a show from the
results. D31 decided it this way: Apple's search, not Podcast Index, and
only admins add shows.

There is **no migration**. `podcasts.itunes_id` is POD1's column (POD1
reading 12 kept it for this), filled here for the first time. The bundle
stays at format v1 (`podcasts` stays *left out*, and with it
`itunes_id`). The flow `crates/server/tests/podcast_search_flow.rs` runs
the server side on a fresh database. A local stub on the loopback stands
in for both Apple's API and the feed host, so the test never reaches the
real Apple API or the internet. The page was checked in headless
Chromium against a private instance of this branch (below).

Audiobookshelf's behaviour cited here is from general knowledge
(behaviour only), as in POD4; it was not re-checked against ABS's
source. Nothing was copied. Apple's answer shape (`collectionId`,
`collectionName`, `artistName`, `feedUrl`, `artworkUrl600`, `genres`,
`trackCount`, `collectionExplicitness`, `releaseDate`) was confirmed on
2026-11-27 with one request made by hand, outside any test.

**The code:**

- `parlour_catalog::podcast_directory` holds the query checks, a pure
  reader for Apple's answer (fixture-tested against
  `crates/catalog/tests/fixtures/podcasts/directory-search.json`, which
  is made-up data), and the client.
- `podcast_admin.rs` gains the search route and the "already added"
  marking. The add route takes an optional `itunes_id`, and the show
  page's data carries it.
- `web/src/routes/admin/podcasts/+page.svelte` holds the search.
- `AppError::Upstream` is a 502 for an outside service that failed on
  the caller's behalf.

**Who (D31).** The search is an admin route under `/api/v1/admin/`, and
it answers 404 to anyone who isn't an admin (401 when signed out), as
POD4's routes do. The search box is on Server → Podcasts, which
non-admins never see. Listeners never search the directory, and no
listener page or answer carries anything of Apple's.

**The API.**

| Route | What |
|---|---|
| `POST /api/v1/admin/libraries/{id}/podcasts/search` `{"query", "country"?}` | Search Apple's directory. 200 with `{country, results}`. |
| `POST /api/v1/admin/libraries/{id}/podcasts` `{"feed_url", "itunes_id"?}` | POD4's add. With `itunes_id`, the show keeps Apple's id (below). |

A library that isn't a podcasts library is a 400, and an unknown one is
a 404, as in POD4.

**The search.**

1. **The query** has its white space folded. These are refused with a
   400, and **nothing is sent to Apple**:
   - an empty query;
   - one over 200 characters;
   - one that looks like a web address (reading 7): "That looks like a
     feed's address, so it wasn't sent to Apple. Add it under "Add a
     show by its address" instead." A paid feed's address carries a
     private token, and Apple must never be handed it.
2. **The store country** is two letters, upper-cased, and `US` when it
   is blank or absent (reading 9). Anything else is a 400.
3. **The request.** Only the server asks Apple. It sends
   `GET {base}/search` with `term`, `media=podcast`, `entity=podcast`,
   `country` and `limit=25`, using Parlour's User-Agent (the feed
   client's, with no contact address).
   - **The base** is `https://itunes.apple.com`.
     `PARLOUR_APPLE_SEARCH_BASE` overrides it for tests and stubs, and
     is never set in production.
   - **The limits:** 15 s all told, and an answer of at most 2 MB.
     Anything but a 200 is a failure.
4. **The answer.** Results are listed in Apple's order. Each has:
   - `itunes_id` (Apple's `collectionId`, else `trackId`);
   - `title` and `author`;
   - `feed_url`;
   - `artwork_url` (reading 5);
   - `genres` (Apple's list without its catch-all "Podcasts", else the
     primary genre);
   - `episode_count` (`trackCount`);
   - `explicit` (Apple's marking);
   - `latest_episode_at` (`releaseDate`);
   - `added` (below).

   What is skipped or blanked:
   - **Skipped:** a result Apple marks as something other than a
     podcast, one without a positive id or a title, and an id seen
     before.
   - **No feed address:** a `feedUrl` that is missing or isn't an
     `http`/`https` address (POD4's check) becomes `null`. Such a
     result can't be added, and says so.
5. **Failures** are a **502** that names Apple and the reason. The
   errors drop the request's URL (`without_url`), which holds the query.
   They never repeat the query or an address. For example:
   - "Apple's podcast directory answered HTTP 503."
   - "Apple's podcast directory couldn't be reached: it took too long."
   - "Apple's podcast directory sent an answer Parlour can't read."
   - "Apple's podcast directory sent an answer larger than 2 MB."
6. **The log** records the library, the country and the counts, never
   the query (reading 6).

**Already added (reading 2).** A result is marked `added: {podcast_id,
title}` when its show is already in **this** library:

- **by Apple's id:** a show added from a search keeps it, even if its
  feed has moved since;
- **else by its feed address**, exactly as Apple lists it: a show added
  by address or OPML has no Apple id.

The page shows "Already added" and an **Open** link to the show's
Server → Podcasts page instead of Add. A show in another podcasts
library doesn't mark the result, because that library may hold it too
(POD4's rule).

**Adding from a result.** "Add" sends POD4's add with the result's feed
address and Apple's id. It is POD4's add path, unchanged:

- **The first check.** The feed is fetched and read in the request, and
  the show is stored with its first check in one transaction (POD4
  reading 1). It gets ABS's default settings, and nothing is
  downloaded.
- **The artwork** is the feed's own, cached in the background
  afterwards (POD6). It is not Apple's.
- **Duplicates.** The same address in the library is a **409** naming
  the show. So is **the same Apple id** in the library (reading 3), so
  what the search marks "already added" can't be added twice.
- **Refusals.** A result whose feed fails the check is refused with a
  400 and the reason ("That address can't be added: not an RSS feed
  (the document's root is <html>)."), and nothing is stored. An
  `itunes_id` that isn't a positive number is refused too.
- **Where the id goes.** `podcasts.itunes_id` is written only here.
  POD2's check never touches it, and an add by address or OPML leaves
  it NULL. The show's page (Details → Added) says "from Apple's podcast
  directory (id …)".

POD4's duplicate message now reads "This library already has that show
(…)" (it said "that feed"), because the duplicate may be found by
Apple's id.

**The page (reading 1).** The search is on Server → Podcasts
(`/admin/podcasts`), under the shows table and above "Add a show by its
address" (POD4's form, renamed from "Add a show"), for the library the
picker has chosen.

- **The box.** A search box and a two-letter "Store" box (default US).
  The search runs when the admin presses Search, never while typing.
- **The results.** One row per result, with:
  - Apple's artwork, else an initial tile;
  - the title, with an "Explicit" badge where Apple marks one;
  - the author;
  - the genres, the episode count and the latest episode's date;
  - the feed address, small, for the admin.
- **The action** on each row:
  - **Add**, which reads "Checking the feed…" while it works. One add
    runs at a time.
  - **Already added** with **Open**.
  - "Apple lists no feed address for this show, so it can't be added."
- **Outcomes**, handled per result as the add form handles them:
  - **A successful add** turns its row into "Already added", says
    "Added "*Show*" with *n* episodes", and reloads the shows table.
  - **A refused or duplicate add** shows its error on that result's
    row, and the row keeps its Add.
- **Errors.** A refused query or a failed search shows its error above
  the results. Changing the library clears the results.
- **On a phone** a row's actions sit under its text.

**Checked in a browser (2026-11-27).**

- **Why not the test instance.** The live test instance still runs a
  build from before POD1 and has no podcast tables. It was not
  redeployed or restarted.
- **The setup.** The checks ran against a private instance of this
  branch on oryx's loopback, with:
  - its own throwaway Postgres;
  - `PARLOUR_APPLE_SEARCH_BASE` pointed at a Python stub on the
    loopback, which answered as Apple and also served feeds with
    tokenised addresses, an HTML page and PNG artwork.
- **The run.** chrome-headless-shell 151 over CDP: **49 checks, 49
  passed**. They cover:
  - the search box's place and default country;
  - five results in Apple's order, with author, genres, count, date,
    feed address and Apple's artwork (sent without a Referer);
  - a publisher's artwork address dropped for an initial tile;
  - the explicit badge;
  - the show added by address marked "Already added", linking to its
    page;
  - the no-feed result saying it can't be added;
  - Add from a result: the row turns, the notice, the table, the Apple
    id stored, and the show's artwork fetched by the server;
  - a refused feed's error on its row, with no token or address, and
    nothing stored;
  - the show page's "from Apple's podcast directory";
  - a new search marking the added show;
  - a feed address typed as a query: refused, never sent to Apple, the
    token not repeated;
  - Apple answering 503, reported without the query;
  - no results;
  - store country CA, sent and shown;
  - switching library: results cleared, and nothing marked in the
    second library;
  - a phone-width layout with no sideways scroll;
  - a non-admin: the search route a 404, the page "Page not found", and
    Apple never reached.
- **What left Parlour.** The browser's only requests off Parlour's
  origin were the result artwork images (Apple's CDN, played by the
  stub), sent with no Referer. Every search the stub saw came from the
  server (Parlour's User-Agent). The server's log held no token and no
  query.
- **Not exercised:** Apple timing out (15 s) or refusing the
  connection. The 2 MB limit, an unreadable answer and a 503 are in the
  flow test.

**Not built here:**

- **Searching from the listener pages** (UI-AUDIO-REFERENCE §4.1's
  Search button for shows and episodes): that is global search (POD6
  reading 14), not the directory.
- **Podcast Index.** D31 chose Apple.
- **Remembering the store country** between visits.
- **Removing a show**, still not built (POD4).
- **Showing Apple's description or episode list** before adding: the
  add reads the feed itself.

#### Readings made in POD7 — for the owner's veto

1. **The search is on Server → Podcasts' list page, not a view of its
   own.**
   - *Where:* under the shows table, above the add-by-address form, for
     the library the picker has chosen.
   - *Why:* the three ways to add a show are then on one page, and
     "already added" is a property of the chosen library.
   - *If vetoed:* moving the section to `/admin/podcasts/search` is a
     page move, not an API change.
2. **"Already added" means in this library, matched by Apple's id
   first, else by the exact feed address.**
   - *Why this library:* a feed is unique per library (POD1), and
     another podcasts library may hold the same show (POD4). Marking a
     show held only by another library would block a legitimate add.
   - *Why exact:* addresses are stored as typed and compared exactly
     (POD4 reading 5). A show added by address whose address differs
     from Apple's listing (`http` vs `https`, a token) isn't marked.
     Adding it then either works (another address of the same show) or
     is refused if the feed is the same address.
   - *If vetoed:* marking across libraries is one condition in the
     query, plus a label naming the other library.
3. **Apple's id is stored at add only, and an id already in the library
   is a duplicate.**
   - *What:* `itunes_id` is written by the add from a search, never by
     a check, an add by address or OPML.
   - *Why the duplicate:* it makes the add agree with the search's
     mark. A show whose feed has moved is still "already added".
   - *Cost:* there is no unique index (that would be a migration), so
     two admins adding the same Apple show at the same moment under two
     different addresses could both succeed. The search marks the
     first.
4. **The page sends the feed address and Apple's id back to the add;
   the server doesn't ask Apple again to confirm the pair.**
   - *Why:* the add route is admin-only, the id is used only for the
     mark and the duplicate check, and a second Apple request per add
     would add a failure point.
   - *If vetoed:* the add looks the id up (`/lookup?id=`) and uses
     Apple's address, ignoring the page's.
5. **Result artwork is Apple's CDN address, shown in the admin-only
   results.**
   - *What:* only `https` addresses on `*.mzstatic.com` are kept. Any
     other address, such as a publisher's, is dropped for an initial
     tile.
   - *Why:* AB6's admin match results show the providers' cover
     addresses the same way. The address is Apple's, not a feed's
     tokenised one, and only an admin's browser loads it, with
     `referrerpolicy="no-referrer"`.
   - *Cost:* Apple's CDN sees the admin's IP. No listener page ever
     loads it.
   - *After the add:* the show's artwork is the feed's, through POD6's
     cache.
   - *If vetoed:* initial tiles only, which is dropping `artwork_url`
     from the answer.
6. **The search is a POST with the query in its body, and the query is
   never logged.**
   - *Why:* a GET would put the query in URLs: the reverse proxy's
     access log, the browser's history. A pasted feed address with its
     token would land there before reading 7 could refuse it.
   - *What Parlour logs:* the library, the country and the counts.
7. **A query that looks like a web address is refused before anything
   is sent to Apple.**
   - *What counts:* one starting `http://`, `https://`, `feed:`,
     `itpc://`, `pcast://` or `www.`, or a single word holding a dot
     and a `/` or `?` (`feeds.example.com/show?token=…`).
   - *What doesn't:* ordinary searches with dots or slashes and spaces
     ("Mr. Robot recap", "AC/DC stories").
   - *Why:* a paid feed's address carries a private token, and Apple
     must not be handed it. The add-by-address form is the place for an
     address.
8. **The limits are 25 results, 15 s, 2 MB, and 200 characters for a
   query.**
   - *The term:* Apple's `term` search, without `attribute`, matches
     titles, authors and more. That is the "title / author search" the
     task asks for.
   - *The pace:* the search runs only when the admin presses Search, so
     Apple is never asked per keystroke.
9. **The store country is a two-letter box, US by default, not
   remembered.**
   - Apple's directory differs by country, and ABS lets an admin choose
     a region.
   - Apple decides which two-letter codes it knows. An unknown one
     gets Apple's own answer (usually no results).
10. **An Apple failure is a 502 with the reason.**
    - *How:* a new `AppError::Upstream` (code `upstream_error`), whose
      message is shown to the admin. `Internal` hides its message, and
      a 400 would blame the admin's input.
    - *In the log:* the message is logged like any 5xx. It holds no
      query and no address.
11. **Results show each feed's address to the admin.** It is Apple's
    public listing, and POD4 shows a show's address on its page by
    design (POD4 reading 6). It appears nowhere else: not in an error,
    the log, a job or a notice.
12. **The "Explicit" badge in the results is Apple's marking.** Once a
    show is added, D41 follows the feed's own `itunes:explicit`
    (POD2). The two usually agree, and where they differ the feed wins.
13. **`PARLOUR_APPLE_SEARCH_BASE` exists for tests and stubs.**
    - When it is set, result artwork on the same origin as that base is
      also kept, so a stub can serve Apple's images.
    - It is unset in production, where only Apple's CDN passes.

### Playlists, collections and bookmarks (POD8, built 2026-11-27)

POD8 builds the server side and the web pages of D35's "what syncs",
apart from progress and sessions, which AB4/AB11/AB8 already built.
That means playlists, collections and bookmarks. Per D35, the **Up
Next queue stays on the device**, so there is no server-side queue,
and playlists replace POD8's original "synced queue". Speed, the sleep
timer and skip intervals stay on the device too. Episode bookmarks
aren't built: ABS has none.

The TODO line names playlists only, but D35 lists all three as what
syncs, and POD6's "Later tasks" names bookmarks as a later task of
this phase. So all three are here (reading 1). CL2 is what later
carries them to the native clients in its sync feed.

Audiobookshelf's behaviour cited here was checked on 2026-11-27 against
its server source on `master` (its collection, playlist and "me"
controllers, its user model and its API router). That reading was for
behaviour only, and nothing was copied.

One migration, `20261205000000_pod8_playlists_collections_bookmarks.sql`,
adds five tables. The timestamp is an ordering key only; it was
written on 2026-11-27. The flow
`crates/server/tests/playlists_flow.rs` runs the API on a fresh
database.

**The code:**

- `crates/server/src/playlists.rs`: a profile's playlists;
- `collections.rs`: a library's collections;
- `bookmarks.rs`: a profile's bookmarks in a book;
- `podcast_api.rs`: POD5's episode query now also takes a list of ids,
  so a playlist reads its episodes with exactly POD5's grant and D41
  rules.

**The tables.**

| Table | What |
|---|---|
| `playlists` | One profile's playlist in one library, or in none when it is of films and episodes (D189): name, description, times. Deleted with the profile or the library. |
| `playlist_items` | An entry: a book, a song, a film or a show's episode (`item_id`) or a podcast's episode (`episode_id`), exactly one, unique per playlist, with a `position`. Deleted with what it holds. |
| `collections` | A library's collection: name, description, times. Deleted with the library. |
| `collection_items` | A book in a collection, unique, with a `position`. Deleted with the book. |
| `bookmarks` | One profile's bookmark in one book: `position_ms` (book-global, as progress) and a `title`, unique per profile, book and time. Deleted with the profile or the book. |

Positions may have gaps. Their unique key is deferrable, so a reorder
rewrites every position in one statement.

**Playlists (D35: per profile, per library, ordered).** Music libraries
have them too since 2026-12-24 ([how](MUSIC.md#playlists)), and films and
shows since 2026-12-29. A playlist of those belongs to no library: each
library of films or shows lists it, and it takes titles from any (D189).

| Route | What |
|---|---|
| `GET /api/v1/playlists?library_id=&item_id=\|episode_id=` | This profile's playlists in the libraries it can reach, by name. Each carries its entry count and length (counting only entries it can reach), up to four covers (Parlour's own addresses), and, when an item or an episode is named, `contains`. |
| `POST /api/v1/playlists` `{library_id, name, description?}` | A new, empty playlist (201) in an audiobooks, podcasts or music library the profile can reach. With a library of films or shows it is one of those, and in no library. Live TV and radio are a 400; a library without a grant is a 404. |
| `GET /api/v1/playlists/{id}?client=` | The playlist with its entries in order. Each entry has its own `id`, a `kind` (`book` / `episode` / `track` / `video`), and the book as the book list shows it, the episode as POD5 serves it (this profile's progress, a tokenised `stream_url`), the song, or the film or show's episode with its place, length and pictures. |
| `PATCH /api/v1/playlists/{id}` `{name?, description?}` | Rename or describe it. An empty description clears it. |
| `DELETE /api/v1/playlists/{id}` | 204. |
| `POST /api/v1/playlists/{id}/items` `{item_id}`, `{episode_id}` or `{album_id}` | Append (201). None of them or several is a 400. What the profile can't reach is a 404. What doesn't go in this playlist is a 400, and a duplicate is a 409. An album, a season or a show adds what it holds and isn't in the list yet. |
| `PUT /api/v1/playlists/{id}/items` `{items: [entry ids]}` | The new order (reading 6). |
| `DELETE /api/v1/playlists/{id}/items/{entry}` | Remove an entry. The answer says `playlist_deleted` when it was the last (reading 5). |

- **Whose.** A playlist is its profile's alone, as ABS keeps one per
  user. Any other profile gets 404, including another profile of the
  same login and an admin. It is reached only while the profile keeps
  its grant on the playlist's library. Without the grant, the playlist
  isn't listed and reads as 404; it comes back with the grant.
- **What it shows (reading 4).** An entry is shown only while the
  profile can reach what it points at:
  - a book through the library grant;
  - an episode through the grant and D41's flag, exactly as POD5;
  - a film or a show's episode through the grant and its age limit, with
    its file there to play (D189).

  An entry out of reach is kept but unseen:
  - it isn't counted or timed;
  - it can't be added, removed or named in a reorder;
  - nothing in an answer mentions it.

  It returns in its own place when it is reachable again. An entry
  goes for good with its book or episode. POD3's retention keeps an
  episode's row, so a retained-out episode stays in a playlist and
  plays through the enclosure redirect (D32 as amended).

**Collections (D35: per library, visible to everyone with access).**

| Route | Who | What |
|---|---|---|
| `GET /api/v1/collections?library_id=&item_id=` | any profile | The collections of the libraries it can reach, by name, with book count, covers and `contains`. |
| `GET /api/v1/collections/{id}` | any profile | One collection with its books in order, each as the book list shows it, with this profile's progress. |
| `POST /api/v1/admin/collections` `{library_id, name, description?}` | admins | A new collection in an audiobooks library (another kind is a 400). |
| `PATCH\|DELETE /api/v1/admin/collections/{id}` | admins | Rename / describe it, or delete it. |
| `POST /api/v1/admin/collections/{id}/items` `{item_id}` | admins | Append a book of the collection's library. Another library's book is a 400, and a duplicate a 409. |
| `PUT /api/v1/admin/collections/{id}/items` `{items: [book ids]}` | admins | The new order, naming every book once (else 409). |
| `DELETE /api/v1/admin/collections/{id}/items/{item_id}` | admins | Remove a book (204). An empty collection stays. |

The admin routes follow POD4's pattern: they live under
`/api/v1/admin/` and are a 404 to anyone else. A profile without a
grant on the library gets 404 for its collections and doesn't see
them listed.

**Bookmarks (D35: per book, a time and a title; books only).**

| Route | What |
|---|---|
| `GET /api/v1/audiobooks/{id}/bookmarks` | This profile's bookmarks in the book, by time. |
| `POST /api/v1/audiobooks/{id}/bookmarks` `{position_ms, title?}` | A bookmark at a book-global time, clamped onto the book (a negative time is a 400). A new one is 201. At a time that already has one, the answer is that bookmark (200), retitled only when a title is sent (reading 11). |
| `PATCH /api/v1/audiobooks/{id}/bookmarks/{bookmark}` `{title}` | Rename. The time stays. |
| `DELETE /api/v1/audiobooks/{id}/bookmarks/{bookmark}` | 204. |

They are reached through the book's grant, like its progress (404
otherwise). They are kept while the grant is away, and go with the
book or the profile. An episode's id is not a book, so these routes
answer 404 for it.

**The web pages.**

- **An audiobooks library** gains a **Collections** view beside Home,
  Books, Series and Authors (UI-AUDIO-REFERENCE §4.2's Collections
  tab). It holds:
  - the library's collections, with "New collection" for admins;
  - "Your playlists", with "New playlist".
- **A podcasts library's page** gains the **Playlists row** above the
  shows (§2.2 / §4.4): this profile's playlists of episodes as round
  buttons, and "New playlist" (reading 13).
- **`/playlist/{id}`.** The entries in order, each with:
  - cover or show art, title, author or show, date, and the length or
    time left;
  - Play, ↑ / ↓ and Remove.

  The page also has Rename and Delete. Removing the last entry warns
  first, then returns to the library.
- **`/collection/{id}`.** The books in order, as the book grid. Admins
  also get Rename, Delete and "Arrange books" (↑ / ↓ / Remove).
- **"Add to playlist"** is on the book page, the episode page and each
  episode row of a show page. It lists this profile's playlists in that
  library, marks the ones already holding the item, and can start a new
  playlist with it. Admins also get **"Add to collection"** on the book
  page.
- **The bookmarks sheet** is in the book player (C7/C11), opened by
  "Bookmarks (n)" under the transport. It has:
  - **Add at** the current time, with an optional title;
  - the list by time: a click on a time plays from there, and each
    has Rename and Delete;
  - "Bookmark at 1:23" shown for an untitled one.

  The episode player has no bookmarks.
- **`?play=1`.** The book page now honours it, as the episode page
  already did, so a playlist's Play starts the book.

**The bundle.** All five tables are *left out* of format v1
(`coverage.rs`; `IMPORT-EXPORT.md` §8):

- playlists and bookmarks are per-profile audio state like
  `book_progress`, so they wait on **D36, still open**, and the
  format-v2 step;
- collections are an admin's work, and their place is the format-v2
  step.

**Checked in a browser (2026-11-27).** The live test instance still
runs a build from before POD1 and wasn't touched. The checks ran
against a private instance of this branch on oryx's loopback:

- **The setup:**
  - its own throwaway Postgres;
  - three Opus books scanned from disk;
  - two shows (one explicit) whose rows were written straight into
    the database, with tokenised fake addresses;
  - an admin with one profile, and a second, non-admin user.
- **The run.** chrome-headless-shell 151 over CDP: **56 checks, 56
  passed**. They cover:
  - a playlist made, filled from three book pages, reordered,
    renamed, an entry removed, each kept across reloads;
  - Play from the playlist starting the book;
  - bookmarks:
    - added at the playing time;
    - an untitled one shown by its time;
    - the list by time;
    - a jump that moved the player and played;
    - a rename and a delete, kept after a reload;
  - a collection made, filled with "Add to collection", arranged and
    renamed;
  - the podcasts Playlists row, episodes added from show rows, and
    D41 turned off and on again hiding and restoring the explicit
    episode and its count;
  - no bookmarks on the episode player;
  - a playlist deleted;
  - the last entry's removal deleting its playlist;
  - the other user seeing the collection in the admin's order, with
    no admin controls, none of the admin's playlists (and "Not found"
    on one), no "Add to collection" and no bookmarks of the admin's.
- **What left Parlour.** The browser's one request off Parlour's
  origin was the episode page's audio metadata following POD5's
  redirect for an undownloaded episode (D32 as amended), which isn't
  POD8's. The token never appeared in the server's log.

**Not built here:**

- a server-side Up Next queue, and playing a playlist through in
  order in the web player (reading 14);
- the podcast Home's built-in filtered views (reading 13);
- episode bookmarks (D35);
- "playlist from a collection" (ABS has one; nothing asked for it);
- the CL2 sync of all three, with tombstones for deletions;
- `library_access.max_rating`, still enforced nowhere (POD5 reading
  14).

#### Readings made in POD8 — for the owner's veto

1. **Bookmarks are built here, not in CL2.**
   - *Why:* D35 lists bookmarks among what the server keeps, and
     POD6's "Later tasks" names them as a later task of this phase.
     The book player is web work Parlour already has.
   - *What CL2 keeps:* carrying them, with playlists and collections,
     to native clients in its one sync call.
2. **A playlist lives in one library, so it never mixes books and
   episodes.**
   - *Why:* D35 says "per profile per library". An audiobooks library
     holds books and a podcasts library holds episodes, so the library
     decides the kind.
   - *ABS differs a little:* its create takes the kind from the items
     sent, and its add doesn't check. In practice its libraries are
     one media type too.
   - *If vetoed:* a mixed playlist needs `library_id` to become
     optional (a migration) and the add check dropped.
   - *Since 2026-12-29* films and shows' episodes do mix, across
     libraries (D189). Books and podcast episodes still don't.
3. **A playlist is its profile's alone: no admin view of anyone
   else's.**
   - As in ABS, where only the owner reaches a playlist, admins
     included.
   - Another profile under the same login is another listener (D29),
     so it gets a 404 too.
4. **An entry out of reach is kept and unseen, not deleted.**
   - *Out of reach* means the grant is gone, or it is an explicit
     show's episode with D41's flag off. It isn't counted, timed,
     addable or removable, and a reorder mustn't name it.
   - In a reorder, the visible entries take the places they held among
     themselves, and hidden ones keep theirs. So turning the flag back
     on puts an episode back where it was.
   - *Why:* D41 already keeps a profile's progress on explicit episodes
     while hidden. A playlist that lost entries whenever an admin
     toggled a flag would be worse.
   - *ABS differs:* it filters nothing (it has no such flag on
     playlists).
   - A deleted book or episode takes its entries with it.
5. **Removing a playlist's last entry deletes the playlist, as in ABS.
   An empty playlist can still be made.**
   - *ABS:* its remove deletes a playlist left empty, and its create
     accepts an empty list. Both are mirrored.
   - *The web:* the page warns before removing the last entry.
   - *Not checked:* whether ABS also deletes a playlist emptied by an
     item's deletion (that model method wasn't read). Here a cascade
     leaves the playlist in place, empty.
   - *If vetoed:* dropping the delete is one statement.
6. **A reorder sends the full list of entry ids; a stale list is a
   409.**
   - *ABS:* its update takes the full items array and refuses a
     length mismatch.
   - *Here:* the list must name every entry the profile can see,
     exactly once. Anything else (a stale page, a repeat, a stranger)
     is a 409, "reload it and try again", and nothing moves.
   - Collections use the same shape with book ids.
7. **Collections hold books only, in an audiobooks library. A podcasts
   library has none.**
   - *ABS:* its create and batch add keep books only.
   - *The UI reference agrees:* the podcasts library's Collections tab
     is "Playlists (D35)" only (UI-AUDIO-REFERENCE §4.2).
   - *If vetoed:* a `podcast_id` / `episode_id` column on
     `collection_items` (a migration).
8. **Only admins create, change and delete collections.**
   - *ABS:* changing one needs its "update" permission (root and admin
     by default), and deleting one its "delete" permission (root only
     by default).
   - *Here:* Parlour has one admin role and no per-user permissions,
     so admins do all three.
   - *Routes:* the admin routes are POD4's pattern, a 404 to anyone
     else. Like POD4's, they don't ask whether the admin's own profile
     has a grant on the library.
9. **Everyone with a grant on the library sees its collections, each
   book with their own progress.**
   - A grant reaches every book of the library, so a collection never
     shows a book its viewer can't reach.
   - `library_access.max_rating` is still enforced nowhere (a known
     gap, not POD8's).
10. **An empty collection stays; names needn't be unique.**
    - ABS removes neither.
    - Names are trimmed, 1–200 characters. Descriptions are up to
      4 000, and empty clears them. The same holds for playlists.
11. **One bookmark per book per time, as ABS. A second add at that
    time answers the first.**
    - *ABS:* its create returns the existing bookmark at that time,
      retitling it if the title differs. Its rename finds a bookmark by
      time, so time is its key and can't be changed.
    - *Here:*
      - The second add answers 200 with the existing bookmark,
        retitled only when a non-empty title is sent.
      - Rename is by the bookmark's id and changes only the title.
      - Times are milliseconds, book-global, clamped onto the book.
        ABS leaves the unit to its client.
      - The title may be empty, and the player then shows "Bookmark
        at *time*".
12. **Bookmarks follow the book's row.** They are kept while the grant
    is away, and deleted with the book. A re-scan that makes the book a
    new item (a moved folder) loses them, as it loses its progress.
13. **The podcast Home's Playlists row: built-in views first, then
    the profile's own. Only the own ones are built here.**
    - *The reference (§2.2 / §4.4):* the row is filtered views first
      (All episodes, Downloaded, In progress), then the profile's
      playlists.
    - *Why not the filtered views:* they need a list of episodes
      across shows, which is the podcast Home task, with its episode
      cards (POD6's "not built"). "Downloaded" means on this device,
      which the web doesn't have.
    - *Where the row sits:* above the shows on the podcasts library's
      page. When the podcast Home is built, the filtered views go
      before these buttons.
14. **The web player doesn't play a playlist through; each entry has
    its own Play.**
    - *Why:* playback still lives inside `/book/[id]` and
      `/episode/[id]`, so "next in playlist" would mean a page change
      per entry. The persistent player bar (UI-AUDIO-REFERENCE §4.2) is
      where a queue-like "play this playlist" belongs, and it is a
      separate web task.
    - *The API is ready for it:* the entries carry everything a
      player needs, `stream_url` included.
15. **Nothing here writes an Activity line.** Playlists and bookmarks
    are a listener's own state, as progress writes are. A collection
    change is an admin's edit, like POD4's show settings, which write
    none either.
16. **No sync cursor or tombstones yet.** Every change stamps the
    playlist's or collection's `updated_at`, and a bookmark has its
    own, ready for CL2's cursor. A deleted row leaves nothing behind
    until CL2 designs tombstones.

---

### Podcasting 2.0 storage (P2.0-1, built 2026-12-23)

`migrations/20261231000000_podcast_namespace.sql`, D51 and D132. A check
stores everything a feed says in the Podcasting 2.0 namespace, and the
listener API answers the parts meant for listeners. Fetching and showing
transcripts is the next section.

| Where | What |
|---|---|
| `ns_extra` (shows and episodes) | Every `podcast:*` element except chapters and transcripts, with its attributes, text and children, as the parser's `FeedTag` (P2.0-0). The columns below are read from it. A later tag can be read from it too, though by then the feed may have dropped the episode. **Never answered**: it holds publisher addresses |
| `podcasts.podcast_guid`, `medium` | The show's `podcast:guid`, when it is a UUID, and its `podcast:medium` |
| `podcasts.funding` | `[{url, text}]`: the show's `podcast:funding` links, https only (D52), at most 10 |
| `value_block` (shows and episodes) | The `podcast:value` block: `{type, method, suggested, recipients: [{name, type, address, custom_key, custom_value, split, fee}]}`. NULL is no block |
| `podcast_transcripts` | Every transcript an episode lists, in feed order: address, type, language and `rel`. One keeps its id while the feed lists its address. It replaces `transcript_url` and `transcript_type`, and the migration moves theirs |

- **Who can be paid (D132).** A recipient is a `node` (a 66-digit public
  key) or an `lnaddress` (`name@example.com`), with a whole `split`. If one
  can't be read, or the block isn't `lightning`, `recipients` is empty.
  An episode with a block of its own never falls back to its show's.
- **Shows that haven't changed.** A 304 skips the parser, so the migration
  clears every show's validators and the next check reads the feed in full.
  A show with automatic downloads off has no scheduled check: press
  **Refresh now** on its page (Server → Podcasts).
- **Sync.** An episode that gains any of this has a new `updated_at`, so
  each app gets it once more. The migration alone changes no `updated_at`.
- **Limits.** 50 transcripts an episode, each address at most 2048 bytes.
  NULs in a feed are dropped, because Postgres can't store them.

**In the API.**

| Answer | Gains |
|---|---|
| `GET /podcasts`, `GET /podcasts/{id}` (the show), sync's `shows` | `podcast_guid`, `medium`, `funding`, `value` |
| `GET /podcast-episodes/{id}` | `transcripts: [{id, language, kind}]`, where `kind` is `captions` or `transcript`; the show's `funding`; and `value`, the episode's own or else the show's |
| sync's `episodes` | `value`, the episode's own only. `null`: use the show's |

Episodes in a show's list and in playlists don't carry these. No answer
carries a transcript's address (POD5).

### Transcripts and search (P2.0-2, built 2026-12-23)

`migrations/20270101000000_podcast_transcripts.sql`, D51 and D133. The
server fetches the transcripts feeds list, and the web episode page and
search page show them. Code: `parlour_catalog::podcast_transcripts`.

- **The job.** The minute tick queues a `fetch_transcripts` job while a
  transcript is due, at most 100 a job, newest episodes first, with 200 ms
  between requests. It has its own worker, so a back catalog never holds up
  a feed check. It uses the feed client and its private-address guard.
  A file may be 10 MB and take 30 s.
- **Which file.** Of the formats a feed lists for one language, one is
  fetched: Podcast Index JSON, else WebVTT, SubRip, HTML, plain text. The
  next is tried only when one fails.
- **Failures.** Tried again after 1, 6, 36 and 216 hours, then given up. The
  job lists the show, the episode and why, never the address.
- **Once.** A fetched transcript isn't fetched again. A correction at the
  same address isn't seen; a new address is a new transcript.
- **Passages.** Captions, and JSON files with one word an entry, are joined
  into passages. A new one starts with another speaker, after 4 s of
  silence, at a sentence's end past 160 characters, or at 320. In caption
  files, a name before a colon (`Ada: Hello`) is the speaker when it starts
  more than one caption.
- **Kept.** Retention deletes an episode's audio, not its transcript.
- **Search.** Every word of the search must be in one passage. Words over 2
  letters match as prefixes, because the index (`simple`) knows no
  language's grammar. An episode is answered once, with its first passage
  and how many there are. On 900,000 passages (3,000 hour-long episodes) a
  rare word took 25 ms and a word in every passage 0.7 s in a development
  build.
- **Who.** The same library grants and explicit rule as every podcast
  answer. Text is shown as text; no HTML from a publisher reaches a page.

On the web, the episode page has a Transcript box: a language choice when
there are several, times that play from there, the passage being spoken
marked, and **Follow playback**, which a scroll by hand turns off. Search has
"Said in podcasts"; a result opens the episode at that passage without
moving the listener's place until they press Play. `docs/API-AUDIO.md` §4.4
has the routes. iOS has the same on a page of its own, opened from the episode
(`TranscriptScreen.kt`). Android and Fire TV have that page too. On a TV each
passage takes the remote, which moves along with the voice until someone steps
away.

### Support links (P2.0-3, built 2026-12-23)

The web show and episode pages list the show's `funding` links under
"Support this show" (`SupportLinks.svelte`); a show without any has no such
heading. The words are the publisher's, so each link also names the site it
opens, or shows only the site when the feed gives no words. A link opens in a
new tab that isn't told which page it came from. The phone apps
list them too. A TV has no browser, so it shows each address.

## Phase 12 — Audio clients: the sync contract (API design; CL1's device tokens, CL2's sync endpoint and CL3's listening sessions built 2026-11-29, CL4's offline downloads and replay, CL5's audio profiles and CL6's contract doc 2026-11-30)

The iOS app is still Phase 6 and Android/Fire TV is Phase 3. This
phase fixes the **server API** those apps will sync against, so the
audiobook and podcast endpoints don't need a v2 the day a native
client lands. Client code is out of scope here.

### Client scope, decided 2026-11-24 (D26, D33–D35)

- **Parlour's own clients only** (D26): the web UI and Parlour's
  mobile apps. No ABS-compat surface, so the API below is the only
  one a client uses. Audiobooks and podcasts live in the same app
  (as ABS's app handles both). The screens are specified in
  `UI-AUDIO-REFERENCE.md`: audiobooks modelled on Audiobooth,
  podcasts on Overcast.
- **Offline is in** (D33): the mobile app downloads books and
  episodes, so CL4 goes ahead. Progress pushed later is last
  arrival wins with the client's own timestamp stored, as ABS does.
- **What syncs** (D35): progress + finished + the hide flag,
  **bookmarks** (books), **listening sessions and stats** (CL3),
  **playlists** (per profile per library, ordered) and
  **collections** (per library, shared). The CL2 sync feed carries
  those, plus shows and new episodes from the libraries a profile
  can reach, instead of "subscriptions". *POD8 (2026-11-27) built
  playlists, collections and bookmarks on the server and the web
  ("Playlists, collections and bookmarks (POD8)"); carrying them in
  the sync feed is CL2's.* **On the device only:** the
  Up Next queue (POD8's synced queue is replaced by playlists),
  playback speed (per book or per show), sleep timer, skip
  intervals.
- **No ABS equivalent — deferred until Jordan asks** (D34/D33/D35):
  one app with video or a separate audio app; iOS before Android
  for audio (D12's order stands meanwhile); audio on the Fire
  Stick; a tablet-specific layout; Smart Speed / Voice Boost.

The original text of this phase follows; where it says "only if
D33/D35 …", read the decisions above.

**Reference experiences** (behaviour only; clean-room rule above):

- *Audiobooks, like the Audiobookshelf client:* library browsing by
  title, author and series; a book page with chapters; a player
  with a chapter scrubber, speed control, sleep timer and bookmarks;
  progress following the owner between phone, tablet and web;
  downloaded books playing offline and syncing back.
- *Podcasts, like Overcast:* a subscription list; per-show episode
  lists; an Up Next queue; per-show settings (speed, how many to
  keep); Smart-Speed / Voice-Boost-style processing. **Those are
  on-device DSP in Overcast.** Parlour's server serves original
  audio, and doing that processing server-side would cost a
  transcode per listen (D35).

**What the server API needs** (CL tasks in TODO):

1. **Device auth for native apps** (CL1): today's auth is a 30-day
   HttpOnly cookie. Native clients get a long-lived, revocable
   device token (`Authorization: Bearer`), listed under Settings →
   Devices. It is stored hashed, as sessions are (D7).
   *CL1 (2026-11-29) built it: "Device tokens (CL1)" below.*
2. **One sync endpoint** (CL2): `GET /api/v1/sync?cursor=` returns
   every change since the cursor: book and episode progress,
   subscriptions, new episodes, deletions (tombstones), and a new
   cursor. A client that was offline for a week catches up in one
   call. The per-resource endpoints of Phases 10–11 stay for simple
   clients and the web.
   *CL2 (2026-11-29) built it: "One sync endpoint (CL2)" below.
   "Subscriptions" are read as D35 has them: the shows and episodes of
   the libraries the profile can reach.*
3. **Listening sessions** (CL3): start/progress/stop for audio, so
   Now Playing and Activity show listeners like viewers, with
   listening-time totals. Whether to keep stats is part of D35.
   *AB8 (2026-11-26) built the server side for the web player: the
   playback reports carry a book's session, `listening_sessions`, Now
   Playing, the Activity line, history and stats ("Listening sessions
   and Home shelves (AB8)"). CL3 is what a native client needs on top:
   its device token, sessions recorded offline and uploaded later, and
   the contract in CL6.*
   *CL3 (2026-11-29) built the token side and the offline upload:
   "Listening sessions (CL3)" below.*
4. **Offline** (CL4, only if D33 says yes): a download manifest per
   book or episode (files, sizes, hashes), and replay of progress
   recorded offline, carrying the client's own timestamps under the
   D33 conflict rule.
   *CL4 (2026-11-30) built both: "Offline (CL4)" below. The replay keeps
   the newer client time, as ABS's own offline sync does; the online
   write stays last-arrival-wins.*
5. **Audio capability profiles** (CL5): which codecs AVPlayer,
   ExoPlayer (Fire OS) and browsers play directly, so the server can
   fall back to an AAC stream only when it must. This is the same
   explicit-profile rule as video (ARCHITECTURE §4).
   *AB10 (2026-11-26) built the profiles and the AAC fallback on the
   server, and the web player uses the `web` profile ("Transcode
   fallback and audio profiles (AB10)"). CL5 is what a native client
   needs on top: naming its profile (`?client=ios` / `android` /
   `firetv`), confirming the profile contents on real devices (AB10
   readings 2–3), and the contract in CL6.*
   *CL5 (2026-11-30) built it: "Audio capability profiles (CL5)" below.
   The profiles were checked against the vendors' pages, since no
   device was in hand. FLAC now converts for Android. The download
   manifests take `?client=`. The facts CL6 needs are reading 6.*
6. **Contract doc** (CL6): `docs/API-AUDIO.md`, with request and
   response examples, written when CL2 lands.
   *CL6 (2026-11-30) wrote it: `docs/API-AUDIO.md` is the contract a
   native app is built against, checked against the code and a private
   instance. What the check turned up is "Contract doc (CL6)" below.*

What a client stores on its own (speed per book, sleep timer, skip
intervals) and what syncs through the server is **D35**.

### Device tokens (CL1, built 2026-11-29)

CL1 lets a native app sign in once and then call the API with
`Authorization: Bearer <token>`. It is the server side only: no app
code, and none of CL2–CL6. The web session is unchanged: its cookie,
its routes and its 30-day lifetime stay as they were. The decisions
that bind it: **D7** (a random value; only its hash is stored), **D26**
(Parlour's own clients), **D41** (the explicit flag applies to
everything the token reaches) and POD5's grant rule. The judgment
calls D7 and the TODO line leave open are readings below, for veto.

One migration, `20261206000000_cl1_device_tokens.sql`, adds one table.
The timestamp is only an ordering key; the migration was written on
2026-11-29.

**`device_tokens`**
- `id`.
- `user_id`, cascading with the user.
- `profile_id`, cascading with the profile.
- `label`: 1–64 characters, trimmed.
- `token_hash`: the SHA-256 hex digest, unique.
- `created_at` and `last_used_at`.

The table holds no value, IP or user agent.

**The token.** It is made the same way as a web session's: 32 random
bytes, sent as 64 lowercase hex digits. It is returned exactly once, in
the answer that creates it. After that, no answer, log line, job,
notice, Activity entry or bundle carries the value. The hash never
leaves the server: the list doesn't show it, and no export carries it,
even with the admin's hash confirm (see **Bundle** below).

**What a token is.**
- **Profile.** It belongs to one user and acts as one of that user's
  profiles, chosen when it is made (reading 1). That profile's
  grants, D41 flag, progress, playlists, bookmarks and listening
  sessions are what it reaches. `GET /api/v1/auth/me` answers the
  user and that profile.
- **Never an admin.** This holds for an admin's own token too
  (reading 4).
- **Lifetime.** It has no expiry and lasts until it is revoked
  (reading 2).

**Where a token is accepted** (`crate::devices::BEARER_ROUTES`;
reading 3). A token works only on the audio listener surface:

| What | Routes |
|---|---|
| who am I, sign out | `GET /auth/me`, `POST /auth/logout` |
| libraries | `GET /libraries`, `GET /libraries/{id}` |
| books | `GET /audiobooks`, `/audiobooks/home`, `/audiobooks/progress`, `/audiobooks/{id}`; `GET`/`PUT`/`DELETE /audiobooks/{id}/progress`; `GET /audiobooks/{id}/tracks/{index}/stream`; `GET /series[/{id}]`, `/authors[/{id}]`; `GET /items/{id}/artwork/{kind}`; `GET /stream/{file_id}`, `/stream/{file_id}/aac.m4a` |
| bookmarks | `GET`/`POST /audiobooks/{id}/bookmarks`; `PATCH`/`DELETE /audiobooks/{id}/bookmarks/{bookmark}` |
| podcasts | `GET /podcasts`, `/podcasts/{id}`, `/podcasts/{id}/artwork`; `GET /podcast-episodes/{id}`, `…/stream`, `…/aac.m4a`, `…/chapters`; `GET`/`PUT`/`DELETE …/progress` |
| listening sessions | `POST /playback/start`, `/playback/progress`, `/playback/stopped`; `GET /listening/sessions`, `/listening/stats` |
| playlists | `GET`/`POST /playlists`; `GET`/`PATCH`/`DELETE /playlists/{id}`; `POST`/`PUT /playlists/{id}/items`; `DELETE /playlists/{id}/items/{entry}` |
| collections | `GET /collections`, `/collections/{id}` (read only) |
| sync (CL2) | `GET /sync` |
| phone (N1–N3) | `GET /server/addresses`, `/profiles`, `/home`, `/search`, `/libraries/{id}/items`, `/items/{id}`; `POST /profiles/{id}/select`, `/items/{id}/playback-info` |

*CL6 (2026-11-30): CL3 and CL4 added `POST /listening/sessions`, the two
`…/download` manifests and `POST /sync/progress` to the list; the full
list as the code has it is in `docs/API-AUDIO.md` §3.2 (CL6 reading 6).*

All the paths are under `/api/v1`. A `GET` route answers `HEAD` too.
On every other route, a request carrying a bearer header is answered
**401 "device tokens aren't accepted here"**, as if it held no
credential. Those routes include:
- every `/api/v1/admin/…` route;
- account and profile management (`/auth/change-password`,
  `/auth/sessions`, profile edits and deletion; D57 allows list and select);
- device management itself;
- the admin OPML export;
- video marks, search history, and direct bearer access to HLS and
  subtitles (the player uses signed media URLs instead).

A unit test checks that every listed route is a real route.

**The bearer header wins.** When a request carries an
`Authorization` header, the cookie is not looked at (reading 5). The
header must be `Bearer <64 hex digits>` matching a live token. A token
is live while three things hold:
- its row exists;
- its user isn't disabled;
- its profile is still that user's.

Anything else is a 401, and the message never repeats the value.
`last_used_at` is refreshed at most every 5 minutes, as a session's
`last_seen_at` is.

**Making one.** There are two ways, and both ask for the password
(reading 6). A profile with a PIN also needs its PIN. A wrong password
counts against the account's sign-in backoff (A1's limiter), and a wrong
PIN against the profile's (D181).
- **On the web**, from Settings → Devices:
  `POST /api/v1/auth/devices` `{label, profile_id, password, pin?}`
  answers 201 `{token, device}`. This route takes a web session only.
  Another user's profile is a 404, admins included.
- **From the app** (reading 7): `POST /api/v1/auth/devices/sign-in`
  `{username, password, label, profile_id?, pin?}`. It takes no
  credential and has the web sign-in's checks and per-IP and
  per-account backoff.
  - Without `profile_id`, it answers 200 `{user, profiles}` for the
    app's profile picker and stores nothing.
  - With `profile_id`, it answers 201
    `{token, device, user, profile}`. `user.is_admin` is false here,
    because that is what the token may do.

**Listing and revoking** (web session only; reading 8). Each user sees
and revokes only their own tokens.
- `GET /api/v1/auth/devices` lists them newest first: id, label,
  profile id and name, created, last used. It never shows the value or
  the hash.
- `DELETE /api/v1/auth/devices/{id}` answers 204. Someone else's token,
  or one already gone, is a 404.

**When a token stops working** (reading 9). A revoked token's row is
deleted, and it is refused on its next request. These revoke it:
- its owner revokes it on Settings → Devices;
- the app signs out with it (`POST /api/v1/auth/logout` with the
  bearer);
- the account's password changes (reading 10): the user's own
  change, an admin's set-password (D37), or D38's adoption when the
  bundle brings the password;
- its profile or user is deleted (the cascade).

While its user is disabled, a token is refused; it works again if the
user is enabled again.

**Stream URLs minted under a token stop with it.**
- When a request authenticated by a device token asks for a stream URL
  (a track's `stream_url` in a book's detail, an episode's
  `stream_url`, playlist entries), the URL's HMAC stream token carries
  the device token's id.
- Such a URL is refused (401 "this device was signed out") once the
  device token is not live, even if a session cookie comes with it.
- Stream URLs a web session minted carry no device id and are
  unaffected.
- AB8's in-memory listening session for that app is not closed by the
  revoke. Its next report is refused, and it drops out of Now Playing
  after 90 s, like any client that stops reporting.

**Never leaked.**
- The value is only in the creation answer. The Activity entries
  (`auth.device_added` and `auth.device_revoked`, the latter reading
  "… signed out of a device" when the app did it) carry the label and
  the profile, never the value or hash.
- Tower's request trace logs method and path only, never headers;
  this was checked at debug level against a private instance.
- The web page holds the new value in page memory only, until Done or
  until the page is left. Nothing is stored in the browser.

**Bundle.** `device_tokens` is **left out of export format v1
unconditionally** (`coverage.rs`). A token hash is a credential, so it
never travels in any format, whatever D36 decides. The apps sign in
again on a new host.

**Web: Settings → Devices** (`/settings/devices`, after Account in the
profile's settings group).
- Like Account, it needs no active profile, since tokens belong to the
  login.
- **Add a device:** name, profile (the active one by default), that
  profile's PIN when it has one, and your password. The new value
  shows once, in a box with Copy and Done.
- **Your devices:** label, profile, added, last used or "never used",
  and a Revoke button for each.
- Account's password section now says that a change also signs out
  every app.

**Checked.**
- **Flow test.** `device_tokens_flow.rs` covers:
  - create, list and revoke, with the password, PIN and other-user
    checks;
  - storage: the hash only, with no column holding the value;
  - no answer but the creating one repeats a value, and Activity
    holds neither the value nor its hash;
  - bearer acceptance, and refusal off the surface;
  - grant and D41 gating, including stream URLs minted before the
    flag went off;
  - revocation, including the minted stream URLs, sign-out, the two
    kinds of password change, a disabled user and profile deletion;
  - the two-step app sign-in;
  - one user never seeing or revoking another's tokens.
- **Unit tests.** The allowlist and its routes, and refusal before any
  database work.
- **Headless Chromium.** Against a private loopback instance of this
  branch, 30 checks: create and see the value once, use it as Bearer,
  revoke and see the next call refused, and a second user not seeing
  the first user's tokens. The live test instance still runs a
  pre-POD1 build and was not touched.

#### Readings made in CL1 — for the owner's veto

1. **D57 supersedes the fixed profile (N10).** A device lists its
   account's profiles with `GET /api/v1/profiles` and switches with
   `POST /api/v1/profiles/{id}/select` and `{}` or `{"pin":"…"}`.
   Web and device share PIN backoff. Only that token changes. A signed
   media URL works only while its profile matches the device's selection.
   Protect adult profiles with a PIN on shared devices.
2. **No expiry.** "Long-lived" is read as lasting until revoked.
   There is no rotation and no idle timeout. Revocation is the
   control: by the owner, by the app, by a password change, or by
   disabling or deleting.
   - *If vetoed:* add `expires_at` with a sliding renewal on use (as
     the session cookie could have).
3. **The listener surface is the audio API, allowlisted route by
   route.**
   - The video routes (playback-info, HLS, subtitles, marks, Home,
     search, item detail) are closed until Phase 3's app needs them.
     Opening them is one line each.
   - A route not on the list answers 401, not 404, to a token, admin
     routes included: there the token is no credential at all, as for
     an anonymous request. A7's 404 is for a signed-in non-admin.
4. **A token is never an admin, even an admin's.** `is_admin` is false
   for a bearer request everywhere: in admin extractors, in inline
   admin checks (collections, OPML) and in `me`. An admin manages the
   server from the web.
5. **A bearer header wins over a cookie.** A request with
   `Authorization` is judged on the header alone. A malformed or
   non-Bearer header is a 401, never a quiet fall-back to the cookie.
6. **Making a token asks for the password again**, as changing the
   username does. A token outlives the 30-day cookie that would
   otherwise be enough to mint a credential that never expires. Wrong
   passwords and PINs count against the account's sign-in backoff.
7. **The app has its own sign-in route**
   (`POST /api/v1/auth/devices/sign-in`). The Phase 12 "Done when"
   says a native client signs in once, so an app needs username and
   password to become a token, not a 64-character paste.
   - It runs in two steps: the profiles to pick from, then the token.
     It has the same checks and backoff as the web sign-in.
   - *If vetoed:* drop the route, and the web page's
     create-and-copy is the only way to get a token.
8. **Each user manages only their own tokens.** No admin creates,
   lists or revokes another user's: making a credential for someone
   else is impersonation.
   - An admin cuts a user's apps off by disabling the user (refused
     while disabled) or by setting a new password (revoked).
   - *If vetoed:* an admin list on Server → Users with a revoke
     action.
9. **Revocation semantics.**
   - The row is deleted, not kept with a revoked mark, so the list
     shows live tokens only and the hash is gone.
   - The next request is refused.
   - Stream URLs minted under the token stop with it, even with a
     cookie beside them.
   - An open listening session isn't closed; it times out of Now
     Playing like a client that went quiet.
10. **What else revokes them.**
    - **A password change revokes every token** of the account:
      self-service, an admin's set-password, and D38's adoption when
      the bundle brings the password. A new password is a credential
      reset.
    - **A PIN change doesn't** revoke the profile's tokens, as it
      doesn't end sessions on that profile.
    - **A disabled user's tokens** are refused, not deleted, so they
      work again on re-enable (as sessions do).
11. **The list shows label, profile, created and last used only.** No
    IP or user agent is stored.
    - *If vetoed:* two columns, filled at the same 5-minute throttle.
12. **Activity gets a line for adding and for revoking a token**, with
    the label (the user's own text) and the profile. A password change
    or a deleted profile revokes tokens without one line per token:
    the password change has its own line.
13. **The token is the session token's format.** That is 64 hex
    digits, with no `parlour_` prefix. A prefix would help secret
    scanners spot a leaked token, at the cost of a second format.
14. **Labels are free text, 1–64 characters, and need not be unique.**
    Two "Phone" entries are told apart by their profile and dates.

### One sync endpoint (CL2, built 2026-11-29)

CL2 is the one call a native app catches up with:
`GET /api/v1/sync?cursor=`. It answers every change since the cursor
for the calling profile, and the cursor to send next time. It is the
server side only: no app code, no CL3–CL6, and no web page (the web
keeps its per-resource endpoints, as simple clients may). The decisions
that bind it are these:
- **D35:** what syncs, and what stays on the device.
- **D33:** last arrival wins, with the client's own time stored. The
  feed only reads.
- **D41:** the explicit flag.
- **POD5's grant rule.**
- **AB11 item 10:** `updated_at` is the server's time on every write.

The judgment calls they leave open are readings below, for veto.

One migration, `20261207000000_cl2_sync.sql`. The timestamp is only an
ordering key; the migration was written on 2026-11-29. It adds:
- **`listening_sessions.updated_at`.** The server's time of a session's
  last change. `last_seen_at` can't serve, because a timed-out session
  is closed *at* its last report, in the past. Existing rows take their
  last change.
- **`sync_tombstones`.** What a delete leaves behind (reading 2).
- **Database triggers.** They write the tombstones, and they stamp a
  playlist or collection when an entry under it is deleted by cascade
  (its book or episode left the catalog). These are the schema's first
  triggers: only a trigger sees a cascade.
- **Two stamps the code was missing.** The show artwork cache now
  stamps the show when `artwork_url` changes, and the session writes
  stamp `updated_at`. Every other carried change already stamped its
  row.

**Request.**
- `GET /api/v1/sync` gets everything: a first sync, or a resync.
- `GET /api/v1/sync?cursor=<the last answer's cursor>` gets the changes
  since.
- `&tz=America/Toronto` sets the time zone the stats' days are counted
  in, as `GET /listening/stats?tz=` does. It is UTC by default, and an
  unknown zone is a 400.

**Authentication.** The endpoint takes the web session cookie and a
CL1 device token, which is on the bearer allowlist (`BEARER_ROUTES`).
A native app's first call with its token is usually this one. The
answer is the active profile's, which for a token is its profile. A
web session with no profile picked gets 400 "select a profile first",
as every listener route does. A revoked token, a disabled user, or no
credential is a 401.

**Answer** (200). This example is a week offline: the cursor was
handed out on 2026-11-22 08:00 UTC. Long texts are cut short.

```json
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
     "artwork_url": "/api/v1/podcasts/c41f…/artwork?v=…",
     "created_at": "2026-11-26T09:00:00Z", "updated_at": "2026-11-26T09:00:00Z"}
  ],
  "episodes": [
    {"id": "e3b9…", "podcast_id": "c41f…", "library_id": "0d8b…",
     "title": "Episode 12", "subtitle": null, "description": "…",
     "published_at": "2026-11-27T05:00:00Z", "season": null, "episode_number": 12,
     "episode_type": "full", "duration_ms": 3540000, "length_ms": 3541880,
     "downloaded": true, "downloaded_at": "2026-11-27T06:00:11Z",
     "size_bytes": 56670208, "enclosure_type": "audio/mpeg",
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
  "stats": {"time_zone": "UTC", "total_ms": 91800000, "sessions": 41,
            "days_listened": 19, "today_ms": 0, "days": ["…"], "books": ["…"],
            "shows": ["…"]},
  "deleted": [
    {"kind": "bookmark", "id": "1e77…", "deleted_at": "2026-11-24T12:00:00Z"},
    {"kind": "episode", "id": "b0c3…", "deleted_at": "2026-11-26T03:00:00Z"}
  ]
}
```

- **Lists.** Each list holds the **current state** of every thing of its
  kind that changed since the cursor. The client upserts each entry by
  its id. Progress has no id of its own, so a book's progress is keyed
  by `item_id` and an episode's by `episode_id`.
- **`deleted`.** It names what is gone since the cursor, by `kind` and
  `id`. The kinds are `book_progress` (a book's id), `episode_progress`
  (an episode's id), `bookmark`, `playlist`, `collection`, `show`,
  `episode` and `listening_session`. A `show` tombstone takes the
  show's episodes with it.
- **`stats`.** It is `GET /listening/stats`'s answer. It is present
  when a session changed and on every reset, and `null` otherwise
  (reading 4).
- **`reset: true`.** The answer is the profile's **whole** state up to
  `as_of`, and `deleted` is empty. The client replaces what it holds.
  `reset_reason` says why (reading 1): `no_cursor`, `other_version`,
  `scope_changed`, `expired` or `ahead`.
- **A no-op.** An answer with nothing new has every list empty,
  `stats: null`, `reset: false` and a fresh cursor.

**Never in the feed.**
- **On-device state (D35):** the Up Next queue, playback speed, sleep
  timer and skip intervals.
- **Stream URLs:** none, and so no stream token (reading 5). A player
  asks the book's or episode's detail for a fresh one when it plays or
  downloads.
- **Publisher addresses:** no feed, enclosure, chapters or transcript
  address, since a paid feed's address can hold a private token (POD4
  reading 6).
- **Credentials:** no device token value, anywhere.

**Who sees what.** The feed shows exactly what the per-resource
endpoints show the same profile:
- **Its own things.** A profile's progress, bookmarks, playlists and
  sessions are only its own.
- **Grants.** Books, shows and episodes count only in libraries it has
  a grant on. Collections are those of its libraries.
- **D41.** With the flag off, an explicit show, its episodes and their
  progress, sessions, playlist entries and tombstones are absent, just
  as they are 404 elsewhere.
- **Playlist entries.** An entry the profile can't reach is left out
  of the playlist's `items`, as the playlist page hides it.

**Writes.** The feed only reads (D33): nothing a sync does writes a
row. Progress goes back through `PUT /audiobooks/{id}/progress` and
`PUT /podcast-episodes/{id}/progress`. There the last arrival still
wins, `client_updated_at` is stored as sent, and `updated_at` stays the
server's time. A write then shows up in the next sync of every
device, the writer's own included.
*CL4 (2026-11-30): progress recorded offline goes back through
`POST /api/v1/sync/progress` instead, where the newer client time wins
and `updated_at` is again the server's ("Offline (CL4)").*

**Checked.**
- **Flow test.** `sync_flow.rs` covers:
  - the cursor walk: empty, then changes, then the next cursor, then a
    no-op;
  - every carried kind, with entries in order and the client's time
    stored;
  - a week-offline catch-up in one call;
  - show and new-episode arrival;
  - deletions as tombstones, cascades included, and deleted then made
    again coming back alive;
  - the commit-lag guard;
  - D41 off, a grant taken away, a video grant (no effect), a
    grant-less profile, a revoked token and a disabled user;
  - read-only;
  - pruning;
  - no token values in any answer.

  The commit-lag check was also run once with the guard switched off,
  and it failed there as it should: the late write was lost.
- **Unit tests.** Cursor encoding and decoding, garbage cursors, where
  an answer starts (each reset reason, the 90-day edge), the scope
  key, and the tombstone rules.

#### Readings made in CL2 — for the owner's veto

1. **The cursor is a server-time horizon plus a key of the profile's
   reach.**
   - **Shape.** It is URL-safe base64 of `1.<µs since 1970>.<16 hex>`.
     The `1` is the format version. The time is the answer's `as_of`.
     The hex is the *scope key*: a hash of the profile, the audio
     libraries it has a grant on, and the explicit shows D41 hides from
     it. Clients treat the whole thing as opaque.
   - **No tiebreak, and no sequence.** An answer holds the rows stamped
     in `[cursor, as_of)`, and the next answer starts at `as_of`, so a
     row is never sent twice or skipped.
   - **The horizon.** `as_of` is 1 s before now (`SETTLE_MS`), or the
     start of the oldest transaction still open on the database,
     whichever is earlier. Rows are stamped with their transaction's
     start (`now()`), so nothing can still commit with a stamp before
     the horizon.
   - **Why not a sequence.** A plain timestamp or sequence cursor
     loses a write that took its stamp before the cursor but committed
     after it. A sequence has the same gap, because its numbers are
     handed out at write time, not at commit.
   - **The cost.** A change appears about a second late. A
     long-running transaction holds the horizon back: the feed lags,
     but it never loses a write. Background workers (autovacuum) are
     not waited for.
   - **A cursor the server can't honour gets `reset: true`**, never an
     error:
     - absent (`no_cursor`);
     - another format version (`other_version`);
     - another scope (`scope_changed`, reading 6), which includes
       another profile's cursor;
     - older than the tombstones kept (`expired`, reading 2);
     - later than the server's horizon (`ahead`): a database restored
       or moved, or the clock gone back.
   - **Garbage** (not base64, not this shape) is a **400**.
   - *If vetoed:* a commit-ordered counter (one locked row bumped by
     every carried write), at the cost of serialising those writes.
2. **Tombstones are a table, written by triggers, kept 90 days.**
   - **The row.** `sync_tombstones` holds kind, entity id, an owning
     profile *or* library, the show's explicit flag, and `deleted_at`.
   - **Why triggers.** Most deletes here are cascades (a scan removing
     a book takes its progress, bookmarks and sessions), and only a
     trigger sees those.
   - **Deleted with its parent.** Something deleted together with its
     parent leaves no tombstone of its own. An episode deleted with its
     show is covered by the show's tombstone. Anything deleted with its
     profile has no one left to tell. A shared thing deleted with its
     library is covered by the grant going, which is a resync.
   - **Lifetime.** Tombstones are kept **90 days** (`TOMBSTONE_DAYS`)
     and pruned on the server's 15-minute tick, together with
     tombstones whose profile or library is gone. A cursor older than
     90 days is an `expired` reset, so the client is never left holding
     something deleted. A tombstone never outlives that.
   - **Why not `deleted_at` on the rows.** Every existing query would
     need a filter, and cascades still delete.
   - *If vetoed:* another lifetime is one constant.
3. **One call, no paging.** An answer carries every change up to its
   horizon, however long the gap: a week offline, or a first sync.
   - **Size.** The largest answers are a reset and a long gap. Each
     episode is a few hundred bytes plus its description, so a few
     thousand episodes are a few MB.
   - *If vetoed:* `limit` plus `more: true`. The cursor would then
     carry a `(stamp, kind, id)` tiebreak to resume inside one stamp.
4. **Listening sessions ride now, and the stats with them.**
   - **Sessions.** They exist server-side (AB8, POD5), and D35 lists
     them, so a changed session (an open one's progress included) is
     in the feed.
   - **Stats.** They are an aggregate, not a list, so the feed sends
     the whole stats answer whenever any session or session tombstone
     is in it, and on a reset. Otherwise `stats` is `null`.
   - **What waits for CL3.** Sessions recorded offline and uploaded
     later. *CL3 (2026-11-29) built them; an upload is carried at upload
     time ("Listening sessions (CL3)", reading 2).*
5. **One list per kind, each entry the thing's whole current state.**
   One mixed change list was not chosen: the client applies each kind
   with its own upsert. References are ids:
   - progress names its book or episode;
   - a playlist lists its entries in order, each with its entry id and
     book or episode;
   - a collection lists its books' ids in order.

   What is not carried:
   - **Books themselves** are not in D35's list. A client looks them
     up through `/audiobooks`.
   - **`stream_url`.** Its token lasts 6 h, and a sync answer is kept
     far longer. The detail routes mint one when playing or
     downloading.
   - **Shows' counts.** Every progress write would change them, and a
     client can count for itself.
6. **Reach that changes is a resync, not tombstones.** If a profile
   loses a grant, gains one, has D41 switched, or an explicit show in
   its reach is marked or unmarked, then the scope key changes and the
   next call is a `scope_changed` reset: the profile's whole state as
   it now is.
   - **Why not tombstones.** Tombstones can only name rows that were
     deleted. A gained grant brings old rows whose stamps are before
     the cursor, so a delta would never send them.
   - **What doesn't count.** Video libraries' grants don't change the
     key. Neither does `max_rating`, which nothing enforces yet.
   - **Explicit tombstones.** A profile without explicit content never
     gets an explicit show's or episode's tombstone.
7. **Tombstones settle against live rows.** An answer has at most one
   tombstone per thing, and none for a thing it carries alive. A book's
   progress cleared and then started again is sent alive, not as
   deleted.
8. **The web session gets the same feed** as a token for the same
   profile. The web doesn't use it yet.
9. **What counts as a change.** A change is a change to what the feed
   carries.
   - **Not a change:** a feed check that only moves
     `last_checked_at`.
   - **Sent again unchanged:** a show whose admin settings changed.
     POD4's settings write already stamped the show, so the feed sends
     the show again, unchanged. That is harmless and was left alone.
   - **A change:** the cached artwork arriving (`artwork_url`), an
     episode downloaded or pruned (`downloaded`, `length_ms`), and a
     playlist or collection losing an entry by cascade.

### Listening sessions (CL3, built 2026-11-29)

CL3 is what a native app needs on top of AB8's listening sessions
(widened to episodes by POD5). It covers two things: using them with
its CL1 device token, and uploading sessions it recorded while
offline. It is the server side only: no app code, and no web page,
since the web player keeps reporting live. The written contract is
CL6's `docs/API-AUDIO.md`. The decisions that bind it are these:
- **D29:** a listen is a session, and closed sessions feed the Activity
  feed.
- **D33:** last arrival wins, with the client's own time stored.
- **D35:** sessions and stats sync; speed, the sleep timer, skip
  intervals and the queue stay on the device.
- **D41**, **POD5's grant rule**, and **CL1's token rules**.

The judgment calls they leave open are readings below, for veto.

One migration, `20261208000000_cl3_uploaded_sessions.sql`. The
timestamp is only an ordering key; the migration was written on
2026-11-29. It adds one column, `listening_sessions.uploaded_at`: the
server's time a session was uploaded, null for one the player reported
live. A check keeps an uploaded session closed. No table was added, so
format v1 is unchanged: `listening_sessions` stays *Proposed* (D36),
with the column (`IMPORT-EXPORT.md` §9).

Code: `upload_sessions` and its rules in `crates/server/src/listening.rs`;
the allowlist entry in `crate::devices::BEARER_ROUTES`.

**Live sessions under a device token.** These needed no new route. CL1's
allowlist already held the three reports, the history and the stats, and
each answers for the token's profile. A native app uses AB8's contract
as the web player does:

| Call | Body | Answer |
|---|---|---|
| `POST /api/v1/playback/start` | `item_id` (a book) or `episode_id`, `position_ms`, `duration_ms`, and `client_name` / `client_version` / `device_name` (display only) | `{"session_id"}` |
| `POST /api/v1/playback/progress` | the same target, `session_id`, `position_ms`, and `listened_ms` since the previous report (pauses excluded) | `{"session_id"}`: a new id if the old session was closed meanwhile, which the app uses from then on. 409 if an admin stopped it |
| `POST /api/v1/playback/stopped` | the same, at the position where it stopped | 204 |
| `GET /api/v1/listening/sessions?before=&limit=` | | the profile's history, newest first |
| `GET /api/v1/listening/stats?tz=` | | its totals, per day, per book and per show |

AB8's rules hold for a token as for the web:
- one open session per profile per book or episode;
- listening time is capped by the clock;
- an hour's silence closes a session.

A session started with a token:
- is recorded against the token's profile;
- shows in **Now Playing** under that profile, with the app's labels;
- writes its `playback.listened` **Activity** line when it closes;
- is in the token's own history and stats.

The book's or episode's position is not the session's. It goes through
`PUT /audiobooks/{id}/progress` or `PUT /podcast-episodes/{id}/progress`,
as before.

**A revoked token.**
- Its next report is a 401 (start, progress and stopped alike).
- Revoking doesn't close the token's open session. Nothing reports for
  it any more, so it leaves Now Playing after 90 s (`live: false` in the
  history), like any client that went quiet.
- The hour's timeout then closes it at its last report (`timeout`), and
  it writes its Activity line.

**Uploading sessions recorded offline.** An app that listened while
offline keeps each session in an outbox, under an id it made, and
uploads them when it is back.

```http
POST /api/v1/listening/sessions
Authorization: Bearer <the device token>
Content-Type: application/json
```

```json
{
  "sessions": [
    {"id": "7d3c9a2e-…", "item_id": "5d0c…",
     "started_at": "2026-11-26T03:30:00Z", "ended_at": "2026-11-26T04:00:00Z",
     "start_position_ms": 60000, "position_ms": 1860000, "duration_ms": 61200000,
     "listened_ms": 1700000,
     "client_name": "Parlour iOS", "client_version": "0.1", "device_name": "Phone"},
    {"id": "a01f44c0-…", "episode_id": "e3b9…",
     "started_at": "2026-11-27T12:00:00Z", "ended_at": "2026-11-27T12:20:00Z",
     "start_position_ms": 0, "position_ms": 1200000, "listened_ms": 1200000},
    {"id": "c9e2b7d1-…", "item_id": "0f4a…",
     "started_at": "2026-11-27T19:00:00Z", "ended_at": "2026-11-27T19:10:00Z",
     "start_position_ms": 0, "position_ms": 600000, "listened_ms": 600000}
  ]
}
```

| Field | |
|---|---|
| `id` | A UUID the app makes once per session and keeps until the upload succeeds. Required; the nil UUID is refused |
| `item_id` / `episode_id` | The book or the podcast episode: exactly one |
| `started_at`, `ended_at` | The app's own clock, RFC 3339. Required; `ended_at` is not before `started_at` |
| `start_position_ms`, `position_ms` | Where the session started and ended, book-global for a book. Required, not negative |
| `duration_ms` | Optional; the book's or episode's length as the app knows it |
| `listened_ms` | Optional; the listening time, pauses excluded. Without it, how far the position moved forward. Either way it is capped at `ended_at − started_at` |
| `client_name`, `client_version`, `device_name` | Optional, display only; cleaned and bounded as the reports' are |

**Answer** (200). There is one result per session, in the order sent:

```json
{
  "results": [
    {"id": "7d3c9a2e-…", "status": "created", "reason": null, "error": null},
    {"id": "a01f44c0-…", "status": "unchanged", "reason": null, "error": null},
    {"id": "c9e2b7d1-…", "status": "rejected", "reason": "not_found",
     "error": "no such book or episode"}
  ]
}
```

- **`status`:**
  - `created`: stored for the first time.
  - `updated`: uploaded before, and stored again because it differed.
  - `unchanged`: uploaded before, identically. Nothing was written.
  - `rejected`: not stored. `reason` says why:
    - `invalid`: its fields don't make a session (reading 4);
    - `too_old`: it started more than 90 days ago;
    - `not_found`: its book or episode is gone or out of the profile's
      reach;
    - `conflict`: its id is taken (reading 9).
- **What the app does with it.** Any status takes the session out of the
  outbox: a rejected one would only be refused again as it is.
- **Errors for the whole call:**
  - **400:** the batch can't be taken: no sessions, more than 100, or
    the same id twice. Nothing in it is stored.
  - **422:** a session that doesn't parse (a missing `started_at`, or
    a time that isn't RFC 3339) refuses the whole batch.
  - **401:** no credential, or a revoked token or disabled user's.
  - **400 "select a profile first":** a web session with no profile.
  - **A network error or 5xx:** the app resends the same batch later.
    The ids make that safe.

**What an uploaded session is.** It is an ordinary `listening_sessions`
row of the calling profile, a token's own profile:
- **Closed.** `end_reason: "stopped"`, with `last_seen_at` and
  `ended_at` at the app's `ended_at`.
- **The app's times, as sent (D33).** `started_at` and `ended_at` are
  stored unchanged; only `uploaded_at` and `updated_at` are the
  server's.
- **History.** It sits at its own `started_at` in
  `GET /listening/sessions`, with `uploaded_at` set and `live: false`.
- **Stats.** It counts on the day it started by the app's clock, in the
  time zone asked for, as a live session does.
- **Activity.** It writes one `playback.listened` line when it is first
  stored: "jordan listened to *Dune* for 28 min". The detail holds the
  app's times and `uploaded_at`.
- **Sync.** It is in the next CL2 feed of every device of the profile,
  stamped at upload time, with the whole stats answer beside it.
- **Never:** it writes no progress, it isn't in Now Playing, it never
  closes or replaces an open live session, and it never touches
  `user_data` or a play count.

`uploaded_at` is new in the history's sessions, the sync feed's
`listening_sessions` entries, and the Activity line's detail. It is null
for a live session; the change only adds a field.

**Checked.**
- **Flow test.** `listening_sessions_flow.rs` covers:
  - token start/progress/stop for a book and for an episode: the
    token's profile, Now Playing, Activity, history and stats;
  - a revoked token: refused reports and a refused upload with nothing
    stored, its open session left open, out of Now Playing after 90 s
    of quiet, and closed by the hour's timeout;
  - an offline batch of a book, an episode and refused sessions of
    every reason;
  - the app's times stored, and the stats' days by the app's start, in
    UTC and in Toronto;
  - the Activity lines;
  - the sync feed carrying the uploads at upload time with the stats;
  - a retry that is `unchanged` and silent in the feed, a changed
    re-upload that is `updated` with no second Activity line, and the
    conflicts;
  - the no-rewind rule, against newer book and episode progress from
    another device and an open live session on the same book;
  - the reach at upload time: no grant, D41 off and then on again, a
    deleted book;
  - batches refused whole, a web session's upload, and no token values
    in any answer.
- **Negative control.** The flow was run once with uploads stamped at
  the app's `ended_at` instead of the server's time. It failed at the
  sync check, as it should: the late upload was lost behind the
  cursor.
- **Unit tests.** Validation (each refusal, a clock that runs fast and the
  90-day edges), the listening-time cap, the batch rules, which stored
  sessions an upload may replace, and the outcome names.

#### Readings made in CL3 — for the owner's veto

1. **One batch endpoint, with a client-made id per session.**
   - **Shape.** `POST /api/v1/listening/sessions` is the history's own
     path. It takes 1–100 sessions and answers per session, so one
     refused session doesn't hold back the rest. A week offline is one
     call, or a few.
   - **Identity.** The session's `id` is a UUID the app makes, and it is
     also the stored id. A retry after a lost answer finds the session
     again instead of making a second one.
   - **A re-upload.**
     - Identical: `unchanged`. No write, no new `updated_at`, so the
       sync feed doesn't send it again.
     - Different: `updated`. Everything but the profile and the target
       is replaced, so the last arrival wins, as D33 has it.
   - *If vetoed:* one session per call (`PUT /listening/sessions/{id}`),
     with the same rules.
2. **The app sends `started_at`, `ended_at` and `listened_ms`, plus the
   two positions.**
   - **Stored as sent.** `started_at`, `last_seen_at` and `ended_at` are
     the app's clock. *Since D179, a session that ends after the
     server's own clock is moved back to end when it arrived. Until then
     one more than 5 min ahead was refused.*
   - **The server's times.** `uploaded_at` and `updated_at` are the
     upload's.
   - **In CL2's feed:** confirmed. The feed reads `updated_at`, so a late
     upload arrives at upload time however old its listen is. The flow
     proves it, and its negative control proves the check can fail.
   - **In the history:** it sits at its own `started_at`, since the
     history pages by start.
   - **`listened_ms`.** It is capped at the session's own span, with no
     5 s slack: both ends are the app's clock.
3. **Sessions are history; progress is current state. An upload never
   writes progress.**
   - **The rule.** The upload path writes only its own
     `listening_sessions` row. It writes no `book_progress` row (a
     book's or an episode's) and no `user_data`. However far behind
     another device a session ended, the position stays where it was.
   - **Live sessions.** An upload never closes or replaces an open live
     session, unlike `start`'s `replaced`, and never overwrites a
     session reported live (reading 9). Two devices make two records.
   - **Where progress goes.** Only through `PUT …/progress`, where D33's
     last arrival wins and `client_updated_at` is stored.
   - **For CL4.** Replaying offline progress is CL4's. Under last
     arrival wins, a replayed old write would still move a newer
     position back. Whether CL4 compares `client_updated_at` is CL4's
     reading, not this one.
     *CL4 (2026-11-30): it compares. The replay keeps the newer client
     time ("Offline (CL4)", reading 1).*
4. **Validation and reach are judged at upload time.**
   - **Refused as `invalid`:**
     - no target or both;
     - `ended_at` before `started_at`;
     - a negative position;
     - the nil id.
   - **`too_old`:** it started more than **90 days** ago
     (`UPLOAD_MAX_AGE_DAYS`). That is the Activity feed's retention and
     CL2's tombstone window, and an app away that long resyncs from
     scratch anyway.
   - **Batch size:** at most **100** sessions (`UPLOAD_MAX_SESSIONS`).
     An id twice in one batch refuses the batch.
   - **Out of reach: `not_found`, and not stored.** That covers a book
     or episode that is gone, one in a library without a grant, an
     explicit show's episode while D41 is off for the profile, and a
     video item. It is the reports' own 404 rule, so the answer doesn't
     tell gone from out of reach.
     - A gone book can't be stored anyway (its row cascades).
     - A session refused for reach is taken if it is sent again once in
       reach.
   - *If vetoed:* "store it and let the reads hide it" works for grants
     and D41, but not for a deleted book.
5. **Stats: confirmed, the same as live.**
   - **Same rows, same queries.** An upload counts in the totals, per
     day (the day it started), per book and per show.
   - **In the feed.** CL2 sends the whole stats answer whenever a
     session changed, so a `created` or `updated` upload brings it. An
     `unchanged` retry is no change and brings `stats: null`.
6. **Episodes: confirmed, as books, live and uploaded.**
   - **Live.** A token's episode session shows in Now Playing under its
     show, writes its line, and is in the history with `show_title` and
     in the stats' `shows`.
   - **Uploaded.** It takes `episode_id` instead of `item_id`. D41 and
     the grant are judged by its show.
   - **Progress.** No episode progress is written either.
7. **A revoked token's upload is refused outright (401)**, before the
   body is read. Nothing is stored, so nothing is "accepted then
   invisible".
   - **Recovery.** The app signs in again (CL1) and resends its outbox
     under the same ids: safe, since nothing was stored. The sessions
     then belong to the profile the new token is for.
   - **A disabled user's tokens** are refused the same way.
8. **An uploaded session ends as `stopped`, marked by `uploaded_at`.**
   No new `end_reason` value was added: the app did stop it. Whether a
   row was uploaded is a separate fact, so it is a separate column.
9. **An id taken by any other session is a conflict, and the stored one
   is left alone.** That covers:
   - another profile's session;
   - a session the player reported live;
   - the profile's own upload, but on another book or episode.

   So a session that began online and went offline midway is **two
   sessions**: the live part, which times out at its last report, and
   the offline rest, uploaded under a new id. Each carries only its own
   listening time, so nothing counts twice.
   - *If vetoed:* let an upload close and extend a live session of its
     own profile and target.
10. **One Activity line per listen, at first upload.**
    - **The line.** The Activity entry's own time is the upload's; the
      app's times are in the detail.
    - **No rewrite.** An `updated` re-upload doesn't rewrite the line or
      add one: the feed is append-only, and the history and stats show
      the new numbers.
11. **A web session may upload too.** The same route works for the
    selected profile, as every listener route takes both credentials.
    The web doesn't use it: it reports live.
12. **`uploaded_at` is in the answers.** The history, the sync feed's
    sessions and the Activity detail carry it, null for live sessions,
    so an app or the web can tell an offline listen from a live one.
    Additive; nothing else changes shape.

### Offline (CL4, built 2026-11-30)

CL4 is what a native app needs to listen offline: a **download
manifest** for a book or an episode, and the **replay** of the progress
it recorded while offline. It is the server side only: no app code, no
web page, and no `docs/API-AUDIO.md` (CL6 writes the contract from this
section). The decisions that bind it are these:
- **D33:** mirror Audiobookshelf's offline behaviour. The app downloads;
  the client's own time is stored.
- **D35:** progress, finished and the hide flag sync; so do bookmarks.
- **D41**, **POD5's grant rule**, and **CL1's token rules**.
- **CL2's feed** and **CL3's rule** that a session upload never writes
  progress.

The judgment calls they leave open are readings below, for veto.

One migration, `20261209000000_cl4_offline.sql`. The timestamp is only
an ordering key; the migration was written on 2026-11-30. It adds one
table, `offline_file_hashes`: a cache of whole-file SHA-256s, keyed by
the file's path on the server, with the size and modification time each
hash was taken at. It is left out of format v1 (`coverage.rs`), so format
v1 is unchanged. The replay writes `book_progress` through its existing
columns (AB11's `client_updated_at` included), so it needs no schema of
its own.

Code: `crates/server/src/offline.rs`; the three routes are on
`crate::devices::BEARER_ROUTES`. The 15-minute tick prunes cached hashes
whose path no track or episode names any more.

**The download manifests.**

```http
GET /api/v1/audiobooks/{id}/download
GET /api/v1/podcast-episodes/{id}/download
Authorization: Bearer <the device token>
```

A book's answer (200), two tracks:

```json
{
  "kind": "book", "id": "5d0c…", "library_id": "a71e…", "podcast_id": null,
  "title": "Dune", "duration_ms": 3600000,
  "downloadable": true, "reason": null,
  "version": "0d5f9c1e…(64 hex)",
  "total_bytes": 500000,
  "files": [
    {"file_id": "8c1b…", "index": 0, "role": "track", "name": "01 - Part 1.mp3",
     "start_ms": 0, "duration_ms": 1800000, "size_bytes": 300000,
     "sha256": "3a7bd3e2…(64 hex)", "content_type": "audio/mpeg",
     "container": "mp3", "codec": "mp3",
     "url": "/api/v1/stream/8c1b…?token=…"},
    {"file_id": "f02e…", "index": 1, "role": "track", "name": "02 - Part 2.mp3",
     "start_ms": 1800000, "duration_ms": 1800000, "size_bytes": 200000,
     "sha256": "9e4c…", "content_type": "audio/mpeg",
     "container": "mp3", "codec": "mp3",
     "url": "/api/v1/stream/f02e…?token=…"}
  ],
  "chapters": [
    {"index": 0, "title": "Book One", "start_ms": 0, "end_ms": 1800000},
    {"index": 1, "title": "Book Two", "start_ms": 1800000, "end_ms": 3600000}
  ],
  "urls_expire_at": "2026-11-30T18:00:00Z"
}
```

An episode's answer has `"kind": "episode"`, its `podcast_id`, one file
with `"role": "enclosure"` whose `file_id` is the episode's own id and
whose `url` is `/api/v1/podcast-episodes/{id}/stream?token=…`, and
`"chapters": []` (an episode's chapters come from
`GET /podcast-episodes/{id}/chapters`).

| Field | |
|---|---|
| `files` | In play order. Each is one original file, never the AAC copy |
| `file_id` | The id the URL serves: a track's media file, or the episode |
| `name` | The file's own name, with no folder: no server path is ever in a manifest |
| `start_ms` | Book-global, as the detail's tracks have it |
| `size_bytes` | What the URL serves, which is the size the catalog holds and the file has on disk now |
| `sha256` | SHA-256 of the whole file, lowercase hex |
| `url` | Fetch it with HTTP Range (a download can resume). It carries a stream token: 6 h, and it stops at once when the device token is revoked |
| `version` | A hash over the kind, the id, and every file's id, size and SHA-256 in order. It changes when any file is added, removed, reordered or changed |
| `downloadable`, `reason` | `false` with a reason when there is nothing to fetch now: `unavailable` (the book is unavailable, or the scan found no track), `not_downloaded` (the episode isn't on the server: it plays through the redirect to its publisher, which has no size or hash), `changing` (a file on disk no longer matches the catalog: gone, unreadable, or another size since the last scan). `files` is then empty and `version` null |
| `urls_expire_at` | When the URLs' tokens run out. After that, ask for the manifest again |

**What the app does with it.**
- **Download.** It fetches each file, checks the bytes against `sha256`,
  and keeps `version` with its copy.
- **A hash that doesn't match.** It fetches the file again. If it still
  doesn't match, the file changed while it was downloading: the app asks
  for the manifest again and starts over from it.
- **Stale copy.** When online, the app asks for the manifest of what it
  holds. Another `version` means the copy is stale. It fetches only the
  files whose `sha256` it doesn't have, and drops the ones the manifest
  no longer lists. An episode's change also shows in the CL2 feed (its
  `size_bytes`, `downloaded`, `updated_at`). A book's files don't, since
  books aren't in the feed (CL2 reading 5), so the manifest is the check.
- **`downloadable: false`.** The app keeps the copy it has and asks
  again later.
- **404.** The book or episode is gone or out of reach: no grant, or an
  explicit show while D41 is off. The answer doesn't say which, as
  everywhere. The app removes its copy.

**Cost.** The first manifest of a file reads it once, at most two files
at a time server-wide. After that a manifest is one `stat` per file, and
the cached hash is used while the file keeps its size and modification
time. A file that changes while it is read gets no hash, so its manifest
is `changing`.

**Reach.** It is the per-resource routes' own. A book is reached through
a grant on its library; an episode through a grant on its show's
library, plus D41's flag. Anything else is a 404. With no credential, a
revoked token or a disabled user, it is a 401. A web session gets the
same manifest for its selected profile.

**The replay of offline progress.** An app keeps its own state of each
book or episode it played offline, with the time it made it, and sends
it when it is back.

```http
POST /api/v1/sync/progress
Authorization: Bearer <the device token>
Content-Type: application/json
```

```json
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
| `item_id` / `episode_id` | The book or the podcast episode: exactly one |
| `position_ms` | Where the app was, book-global for a book. Required, not negative; clamped onto the book or episode |
| `finished` | Optional; the app's finished flag. Without it, the library's finish rule decides from the position, as for an online write |
| `hidden` | Optional; hidden from Continue Listening. Without it, a moved position clears the flag and an unmoved one keeps it (AB11) |
| `client_updated_at` | Required. When the app made this state, by its own clock, RFC 3339. It is what the rule compares |

**Answer** (200). One result per record, in the order sent:

```json
{
  "results": [
    {"item_id": "5d0c…", "episode_id": null, "status": "stale",
     "reason": null, "error": null,
     "progress": {"position_ms": 3000000, "duration_ms": 3600000, "finished": false,
                  "finished_at": null, "last_listened_at": "2026-11-30T10:00:00Z",
                  "updated_at": "2026-11-30T10:00:00.4Z", "hidden": false,
                  "client_updated_at": "2026-11-30T10:00:00Z"}},
    {"item_id": "0f4a…", "episode_id": null, "status": "applied",
     "reason": null, "error": null, "progress": {"position_ms": 2400000, "finished": true, "…": "…"}},
    {"item_id": null, "episode_id": "e3b9…", "status": "rejected",
     "reason": "not_found", "error": "no such book or episode", "progress": null}
  ]
}
```

- **`status`:**
  - `applied`: newer than what was stored, and written.
  - `unchanged`: already stored as sent (a retry). Nothing was written.
  - `stale`: what is stored is newer, or the progress was cleared after
    this record was made. Nothing was written.
  - `rejected`: not taken. `reason` says why: `invalid`, `too_old` or
    `not_found` (reading 4).
- **`progress`:** the progress stored after the record, which the app
  takes as its own. For a `stale` record it is the newer progress, and it
  is `null` when the progress was cleared. It is `null` for `rejected`.
- **What the app does with it.** Any status takes the record out of its
  outbox.
- **Errors for the whole call:**
  - **400:** the batch can't be taken: no records, more than 100, or the
    same book or episode twice. Nothing in it is applied.
  - **422:** a record that doesn't parse (a missing `position_ms` or
    `client_updated_at`, or a time that isn't RFC 3339) refuses the
    whole batch.
  - **401:** no credential, or a revoked token or disabled user's.
    Nothing is applied.
  - **400 "select a profile first":** a web session with no profile.
  - **A network error or 5xx:** the app resends the same batch. A
    record already applied comes back `unchanged`.

**Where a replay differs from an online `PUT …/progress`.** It uses
AB11's rules (`audiobooks::apply_write`: the library's finish rule,
clamping, the hide flag) except where noted here:

| | `PUT …/progress` (online) | `POST /sync/progress` (replay) |
|---|---|---|
| Conflict rule | Last arrival wins | Newer client time wins (reading 1) |
| `client_updated_at` | Optional (the server's time when absent) | Required |
| `position_ms` | Optional | Required: a record is the app's state |
| `finished: false` on a finished book | Un-finishing by hand: the position goes to 0 | The app's state: the position stays as sent |
| `last_listened_at`, `finished_at` | The server's time | The app's `client_updated_at`. `last_listened_at` moves only when the position did |
| `updated_at` | The server's time | The server's time (so the feed carries it) |
| Shape | One book or episode per call | 1–100 records, one result each |

**Checked.**
- **Flow test.** `offline_flow.rs` covers:
  - manifests under a token for a two-track book with chapters and for a
    downloaded episode: sizes, hashes of the bytes, the files fetched
    through their URLs with the token alone, and Range;
  - the hash cache, and stale-copy detection: a file changed in place is
    a new `version`, with only its hash changed. A file grown on disk
    before a scan, or gone, is `changing`; an unavailable book is
    `unavailable`; an episode not on the server is `not_downloaded`;
  - reach: no grant, D41 off, a deleted book, wrong kinds and garbage
    ids, no credential, a web session, and a revoked token with its
    manifest's URLs;
  - the replay's rule, with the rewind hazard (a week-old record against
    newer progress from another device is `stale` and hands the newer
    progress back), a newer deliberate rewind, the finished and hide
    flags both ways, the shelf, and a book and an episode;
  - progress cleared after the listen staying cleared, and a later
    listen starting it again;
  - validation and whole-batch refusals, each storing nothing; D41 off
    and then on again; a revoked token; a web session; one profile's
    replay leaving another's progress alone;
  - an idempotent retry, also with nanoseconds below the database's
    microsecond;
  - the replay in the CL2 feed at replay time, and stale and unchanged
    records absent from it;
  - one offline listen sent both as a session and as progress: no
    session from the replay, no progress from the upload, no Activity
    line;
  - a retried offline bookmark;
  - pruning the hash cache.
- **Negative control.** The flow was run once with the rule switched off
  (every record applied, the SQL guard removed). It failed at the rewind
  check, as it should: the week-old record moved the book back.
- **Unit tests.** Validation (each refusal, a clock that runs fast and the
  90-day edges, the cut to microseconds), the batch rules, the conflict
  rule (newer, older, tie, retry, cleared), the replay's state rules,
  manifest versions, file names, the whole-file hash, and the outcome
  names.

#### Readings made in CL4 — for the owner's veto

1. **The replay keeps the newer client time. The online write stays
   last-arrival-wins.**
   - **The rule.** A replayed record is applied only when its
     `client_updated_at` is strictly later than the stored progress's
     time: its `client_updated_at`, or `updated_at` for a row written
     before AB11 stored one. An equal time is `unchanged` if the record
     matches what is stored, and `stale` if not, so the stored write
     keeps it. An older record is `stale`. Positions are never compared,
     so a newer deliberate rewind applies, and an older record further
     ahead does not.
   - **Why compare.** Audiobookshelf's own offline progress sync works
     this way (reading 2), and D33 is "mirror ABS's offline behaviour".
     D33's sentence "the server doesn't compare positions or times"
     describes ABS's ordinary progress write. That is Parlour's
     `PUT …/progress`, which is unchanged. It also meets the Phase 12
     "done when": a client back from a week offline doesn't clobber
     newer progress from another device.
   - **The record is whole.** `finished` and `hidden` ride with their
     record, so they win or lose together with its time:
     - A replayed `finished: true` finishes a book only if it was made
       after the stored write. It does **not** finish a book another
       device un-finished later.
     - A newer `finished: false` on a finished book keeps the app's
       position (the table above), because it is the app's state, not
       an un-finish by hand.
     - A replayed `hidden: true` takes the book or episode off Continue
       Listening only when newer. An older `hidden: false` doesn't put
       it back.
     - Without `hidden`, a moved position clears the flag (AB11).
   - **Cleared progress.** A record for progress that is gone is judged
     against its CL2 tombstone. Cleared at or after the record's time:
     `stale`, and it stays cleared. Cleared before: a new start.
   - **Clocks.** The comparison mixes devices' clocks, as
     `client_updated_at` always has. The 5-minute allowance into the
     future (CL3's) bounds how far a fast clock can win. A cleared row's
     time is the server's.
   - **Races.** The upsert repeats the comparison in SQL, so a write
     that lands between the read and the write is never overwritten by
     an older record. The record then comes back `stale`.
   - *If vetoed:* "pure last arrival" is the one-line rule `applied`
     always, with the rewind hazard that the negative control shows.
2. **The D33 ambiguity: established from ABS's documentation, as far as
   it goes.** No app source was read. Audiobookshelf's own public API
   documentation (the `audiobookshelf-slate` docs, "Sync Local Media
   Progress" and "Sync Local Sessions"; read as behaviour, nothing
   copied) says:
   - **The progress sync.** A client sends its local progress to a
     dedicated sync endpoint. The server compares each item's local
     `lastUpdate` with its own and keeps the newer. Its answer lists the
     items the client must update locally because the server's are
     newer. The docs mark that endpoint "soon deprecated", and the docs
     as a whole "out of date".
   - **The session sync.** Uploading local sessions in a batch reports
     per session whether the item's progress was synced too. The
     condition isn't documented.
   - **The ordinary progress write** has no comparison documented.

   So the server does the merge, and the client hands it the local
   state and takes the answer back. Whether the app also reads the
   server's progress first (on opening a book, say) can't be
   established without its source. **The replay rule assumes the app
   pushes blind.** It is safe either way, since the server compares and
   hands the newer progress back (`progress` on `stale`). ABS's session
   sync may also move progress. Parlour's doesn't (reading 6).
3. **Two manifest routes, one shape.**
   - **Routes.** `GET /audiobooks/{id}/download` and
     `GET /podcast-episodes/{id}/download` sit beside each kind's other
     routes, and the path says the kind. The shape is shared, with
     `kind`, and `role` on each file: `track` for a book's chapter
     files, `enclosure` for an episode's one file.
   - **What identifies a file.** `file_id` (stable for a track's row, the
     episode's id for an enclosure), `size_bytes` and `sha256`.
   - **The hash.** A whole-file SHA-256, so the app can verify every
     byte it downloaded. It is not SEG3's partial `file_hash` (the size
     plus the first and last 4 MiB), which can't catch a corrupt middle.
     It is computed on the first manifest and cached by path, size and
     modification time.
   - **What it leaves out.** Progress (the sync feed and
     `GET …/progress` carry it), the AAC copy (CL5 decides what a client
     can't play), and any server path or publisher address.
     *CL5 (2026-11-30): with `?client=`, a file the profile can't play
     is listed as its AAC copy. See "Audio capability profiles (CL5)".*
   - **Gone, out of reach, or explicit with D41 off.** A 404, the same
     as everywhere, and the app removes its copy (above).
   - *If vetoed:* one `GET /api/v1/downloads/{kind}/{id}` route.
4. **Replay limits.**
   - **Age.** A record more than **90 days** old (by its
     `client_updated_at`) is `too_old`. That is CL2's tombstone window
     on purpose: the rule for cleared progress (reading 1) needs the
     tombstone, which is kept 90 days. An older record could bring back
     progress someone cleared after it. It is also CL3's session limit;
     an app away that long resyncs from scratch anyway.
   - **The future.** A record ahead of the server's clock would win every
     later comparison. *Since D179 it counts as made when it arrives. Until
     then one more than 5 minutes ahead was `invalid`.*
   - **Batch.** 1–**100** records per call (CL3's size). Each book or
     episode appears once, because the app sends its latest state, not
     a history.
   - **Out of reach: `not_found`, nothing stored.** That covers gone,
     no grant, an explicit show's episode with D41 off, a video item,
     and the wrong kind. It is CL3's rule, judged at replay time, so a
     record refused for reach is taken if it is sent again once in
     reach.
   - **Idempotent.** A retry is `unchanged` and writes nothing. The
     time is cut to the microsecond the database keeps before it is
     compared and stored, so a time sent in nanoseconds still matches.
5. **The sync feed: confirmed.**
   - **Stamping.** An applied record stamps `updated_at` with the
     server's time, so the CL2 feed carries it in the next sync of
     every device, the replaying one's included, however old the listen
     is. The entry's `client_updated_at` is the app's time.
   - **Silent records.** `stale` and `unchanged` records write nothing,
     so the feed doesn't send them again.
   - **Tombstones.** A replay never resurrects a tombstone. Progress
     cleared after the offline listen stays cleared, and the feed keeps
     its tombstone. A listen made after the clearing is a new start,
     and the feed carries it alive (CL2 reading 7).
6. **Sessions stay apart from progress: confirmed.**
   - **Each path writes its own rows.** The replay writes only
     `book_progress`. It writes no `listening_sessions` row, no Activity
     line and no `user_data`. CL3's upload writes no progress.
   - **One listen sent both ways.** A listen uploaded as a session and
     replayed as progress is one session, from the upload, and one
     progress write, under the rule. The session's end position never
     moves the progress.
7. **Offline bookmarks: no new path in CL4.** POD8's routes are on the
   token allowlist and already safe to replay:
   - `POST …/bookmarks` at a time the book already has a bookmark answers
     that bookmark (200), so a retry makes no duplicate.
   - `PATCH` renames.
   - A `DELETE` retried after a lost answer is a 404, which the app
     reads as done.

   An app sends what it bookmarked offline through those routes when it
   is back, and the CL2 feed carries the result. Bookmarks have no
   client time, so there is no conflict rule: a bookmark another device
   deleted comes back if an offline device adds it again.
   - *Later step, if wanted:* a batch replay with the client's times and
     tombstone checks, like reading 1.
8. **Episodes as well as books: confirmed.** The manifest and the
   replay both work under a token for a book with chapter files and
   for an episode. An episode not downloaded on the server has no
   manifest files (`not_downloaded`), but its progress replays like any
   other. Its length is the feed's.

### Audio capability profiles (CL5, built 2026-11-30)

CL5 builds what a native app needs on top of AB10's profiles. The app
names its profile and the server decides each book track, episode and
download against it. The profile contents are checked against the
vendors' own pages. The facts CL6 needs for `docs/API-AUDIO.md` are
recorded here (reading 6); CL6 writes that doc.

- **Scope:** server API only. There is no app code, no web page (the web
  player already names `web` and is unchanged) and no
  `docs/API-AUDIO.md`.
- **Storage:** no migration and no new table; the profiles are code.
  Format v1 is unchanged.
- **Code:**
  - `crates/playback/src/lib.rs`: the Android profile's correction.
  - `crates/server/src/playback.rs`: `audio_client`, `CLIENT_NAMES`,
    the shared `AudioPlanDto` and `audio_copy`.
  - `crates/server/src/offline.rs`: `?client=` on the manifests and the
    hash pruning.
  - `audiobooks.rs`, `podcast_api.rs`, `playlists.rs`: one name rule.
- **Flow:** `audio_profiles_flow.rs`.

**Sources read on 2026-11-30.** Behaviour only; nothing copied.
- **Android:** Media3's "Supported formats" and "Troubleshooting"
  pages, and Android's platform "Supported media formats" page.
- **Fire TV:** Amazon's Fire OS overview, the Fire OS 7 and 8 pages,
  "Identify Fire TV devices" and "Requirements for multimedia apps".
  The per-model spec pages render their tables with script, or are
  gone, so they gave no codec rows.
- **Apple:**
  - the HLS authoring specification;
  - the archived Core Audio supported-formats table (OS X 10.5);
  - the retired iOS "Using Audio" guide;
  - Apple's tech-spec pages for the iPhone 15 and Apple TV 4K.

  The AVFoundation `AVFileType` and `kAudioFormatFLAC` reference pages
  returned their titles only.

No device was in hand. What still rests on general knowledge is listed
for the apps' first device tests (readings 1–2).

#### The profile names on the wire

| `?client=` | Who sends it | Audio profile | Answers name it |
|---|---|---|---|
| `web` | the web UI (every browser) | browsers | `web` |
| `ios` | the iOS / iPadOS app | Apple (AVPlayer) | `ios` |
| `tvos` | an Apple TV app | Apple (AVPlayer) | `tvos` |
| `android` | the Android phone / tablet app | Android (ExoPlayer) | `android` |
| `androidtv` | the Android TV flavour (Fire TV included, D12) | Android (ExoPlayer) | `androidtv` |
| `firetv` | alias of `androidtv` | Android (ExoPlayer) | `androidtv` |

- **Matching.** Names are matched exactly, in lower case.
- **No name.** The answer is AB3's: original files and `plan: null`.
  The manifests are CL4's.
- **Unknown names.** Anything else is a **400** on every audio route,
  with one message that lists the names:
  `unknown client profile "IOS" (web, android, androidtv, firetv, ios, tvos)`.
  That covers a wrong case, an empty `?client=` and a made-up name.
- **The apps send:**
  - the iOS app: `ios`, and `tvos` for an Apple TV build;
  - the Android app: `android` on a phone and `androidtv` on a TV,
    whatever its brand.

#### The profiles, confirmed

What each profile does with a source, after CL5. *Direct* plays the
file; *copy* puts its AAC into MP4 untouched; *AAC* converts it.

| Source (container / codec) | `web` | Android (`android`, `androidtv`, `firetv`) | Apple (`ios`, `tvos`) |
|---|---|---|---|
| MP4 (`.m4a`/`.m4b`) / AAC | direct | direct — platform page | direct — device specs list AAC |
| MP3 / MP3 | direct | direct — platform page | direct — iOS guide, device specs |
| WAV / 16- or 8-bit PCM | direct | direct — platform page ("8- and 16-bit linear PCM") | direct — *general knowledge for `.wav` on iPhone* (reading 2) |
| MP4 / ALAC | AAC | AAC — no platform decoder listed | direct — iOS guide, device specs |
| FLAC / FLAC | AAC | **AAC (CL5 correction)** | direct — *device specs list FLAC, no container or version* |
| Ogg / Opus, Vorbis | AAC | direct — platform page (Opus from Android 5.0) | AAC — no Apple source lists Ogg, Opus or Vorbis |
| Ogg / FLAC | AAC | **AAC (CL5 correction)** | AAC |
| ADTS (`.aac`) / AAC | copy | copy — "only seekable using constant bitrate seeking" | copy |
| ASF (`.wma`) / WMA | AAC | AAC | AAC |
| MP3, FLAC, Opus or Vorbis inside MP4 | AAC | AAC — Android 10+ only, or not listed | AAC |
| AC-3 / E-AC-3 | AAC | AAC — not on the platform page | AAC — listed for HLS, and on the device specs with no container; left out as in AB10 |
| 24-bit or float WAV | AAC | AAC | AAC |

The web column is AB10's, unchanged.

**The one correction: FLAC on Android.**
- **What the sources say.** Media3's supported-formats page says
  ExoPlayer's own FLAC extractor relies on a platform FLAC decoder,
  "required from API level 27" (Android 8.1). Without Media3's FLAC
  library extension, nothing older decodes it. AB10's profile is the
  platform decoders only.
- **Which devices that leaves out.** Amazon's Fire OS overview gives
  Fire OS 5 as API 22 and Fire OS 6 as API 25. The household sticks'
  Fire OS versions are not known (TODO R5). The Android app's floor is
  not set (Phase 3).
- **The result.** FLAC, in `.flac` or in Ogg, converts for every
  Android name. Unit test: `android_converts_flac_in_either_container`.
  POD5's flow had asserted Android FLAC as direct, and now asserts the
  conversion. Opus stays: its decoder dates from Android 5.0 (API 21),
  below every Fire OS.

**Apple: nothing to correct.** No Apple source read contradicts the
profile. What the sources leave unsettled is reading 2's device list.

#### Every audio route, and what it decides

| Route | `?client=` | What it gives with a name |
|---|---|---|
| `GET /audiobooks/{id}` | yes | `plan` per track; `stream_url` is the AAC copy where needed; starts the resume track's copy; remembers the plan for Now Playing |
| `GET /podcast-episodes/{id}` | yes | `plan`; copy URL where needed; starts the copy; remembers the plan for Now Playing |
| `GET /podcasts/{id}` | yes | each downloaded episode decided, as the episode route does it; starts nothing and remembers nothing |
| `GET /playlists/{id}` | yes | episode entries decided, as on the show page. Book entries are the book list's shape (no tracks), so they carry no plan |
| `GET /audiobooks/{id}/download` | **yes (new in CL5)** | each file decided; a file the profile can't play is listed as its AAC copy |
| `GET /podcast-episodes/{id}/download` | **yes (new in CL5)** | the same for the episode's one file |
| `GET /stream/{file}/aac.m4a`, `GET /podcast-episodes/{id}/aac.m4a` | — | the copy itself, whatever the profile (AB10 reading 13) |
| `GET /stream/{file}`, `GET /audiobooks/{id}/tracks/{index}/stream`, `GET /podcast-episodes/{id}/stream` | — | the original, always |
| `GET /audiobooks`, `/audiobooks/home`, the sync feed | — | no stream URLs at all |

**Download manifests with a profile.**
`GET /audiobooks/{id}/download?client=ios` decides every track as the
detail does.
- **Each file** gains `delivery` (`file` or `aac`) and `plan`, both
  null without a name.
  *CL6 (2026-11-30): in the code `delivery` is never null; it is
  `file` without a name (CL6 reading 1).*
- **A file the profile can't play** is listed as its copy:
  - its own `size_bytes` and `sha256`;
  - `content_type: audio/mp4`;
  - its `name` with `.m4a` for the extension;
  - its `url` on the `aac.m4a` route.

  `codec` and `container` stay the source's, as on the detail. The
  `version` therefore differs between profiles, and it changes when a
  copy is made again.
- **While copies are made** the answer is `downloadable: false`,
  `reason: converting`. Each request starts the next copies, so that
  no more than **two** of this manifest's copies are in the making at
  once. The app asks again, as it would after the stream's 503.
- **A copy that can't be made** (ffmpeg failed on the source) is
  `reason: conversion_failed`.
- **Hashes.** A copy's hash is cached like a file's. The quarter-hour
  pruning keeps a copy's hash while its track or episode exists.

Example: a two-track Ogg book for an iPhone, once the copies are made.
`…` marks values left out.

```json
GET /api/v1/audiobooks/7c1e…/download?client=ios
{
  "kind": "book", "id": "7c1e…", "downloadable": true, "reason": null,
  "version": "5b0f…", "total_bytes": 3145728,
  "files": [
    {"file_id": "a1…", "index": 0, "role": "track", "name": "01.m4a",
     "start_ms": 0, "duration_ms": 1800000, "size_bytes": 1572864,
     "sha256": "9e…", "content_type": "audio/mp4",
     "container": "ogg", "codec": "opus", "delivery": "aac",
     "plan": {"action": "Transcode", "reason": "CodecUnsupported",
              "mode": "transcode", "delivery": "aac", "client": "ios"},
     "url": "/api/v1/stream/a1…/aac.m4a?token=…"},
    …
  ],
  "chapters": […], "urls_expire_at": "…"
}
```

The same request while the copies are made:

```json
{"kind": "book", "downloadable": false, "reason": "converting",
 "version": null, "total_bytes": 0, "files": [], …}
```

**A book track for a named profile** (the detail's `tracks[]`; the
episode route's fields are the same, beside `delivery`):

```json
GET /api/v1/audiobooks/7c1e…?client=firetv
{"index": 0, "file_id": "a1…", "container": "flac", "codec": "flac",
 "content_type": "audio/mp4", "stream_url": "/api/v1/stream/a1…/aac.m4a?token=…",
 "plan": {"action": "Transcode", "reason": "CodecUnsupported",
          "mode": "transcode", "delivery": "aac", "client": "androidtv"}, …}
```

The fallback stream behaves as AB10 built it. `GET` the URL; while the
copy is made the answer is `503` with `Retry-After: 2`; then `200` or
`206` with `Content-Type: audio/mp4`, Range included.

#### Readings made in CL5 — for the owner's veto

Each is a reading inside TODO CL5, AB10's readings and ARCHITECTURE §4,
not a new decision.

1. **The Android profile, confirmed — with one correction.**
   - **Confirmed by Android's pages:**
     - AAC in MP4;
     - MP3;
     - 8- and 16-bit WAV;
     - Vorbis in Ogg;
     - Opus in Ogg, from Android 5.0.
   - **Left out, as AB10 had them:**
     - ALAC, WMA and AC-3 / E-AC-3: the platform page lists no decoder
       for them.
     - MP3 and Vorbis inside MP4: "Android 10+" on that page. FLAC and
       Opus inside MP4: the page lists MP4 without a version, but
       ExoPlayer's page doesn't, so they stay converted (harmless).
     - ADTS: "only seekable using constant bitrate seeking", off by
       default, so it is copied into MP4.
   - **Corrected:** FLAC, as above. The profile's floor is now stated:
     Android 5.0 (API 21) and later. Every Fire OS meets it: Fire OS 5
     is API 22, 6 is 25, 7 is 28, and 8 is 29/30 (the owner's Ember TV
     reports Fire OS 8.1.8.5). Media3's own minimum SDK was not on the
     pages read.
   - *If vetoed:* set the Android app's floor at API 27, which TODO R5
     has to allow for the sticks, or bundle Media3's FLAC extension.
     Then FLAC goes back in, a one-line change to the table.
   - **`firetv` doesn't get its own profile.** Amazon's pages give no
     codec rows: the model spec tables don't render, and the
     multimedia requirements list no codecs. The one audio fact found
     is that encoded Dolby can be passed through HDMI without being
     decoded, which depends on the TV or receiver. Nothing makes a
     Fire TV play differently from another Android 5.0+ device under
     the platform decoders. If R5 finds the household sticks are all
     Fire OS 7+, that still doesn't split the profile: phones below
     API 27 would remain.
   - **For the Android app** (Phase 3), not the server:
     - **Exact MP3 seeking.** ExoPlayer's troubleshooting page says
       VBR MP3 seeking by the Xing header is "often imprecise". An
       exact seek needs `FLAG_ENABLE_INDEX_SEEKING`, which scans the
       file. A book resumed in a VBR MP3 may land seconds off unless
       the app sets that flag.
     - **ADTS.** An ADTS stream is only seekable with constant-bitrate
       seeking. The server never serves raw ADTS to any profile.
   - **To check on the first Android device:**
     - FLAC in Ogg and in `.flac` fails without the extension below
       API 27;
     - Opus and Vorbis in Ogg play and seek on the household Fire OS
       version;
     - `audio/ogg`, `audio/wav` and `audio/mpeg` responses with no file
       extension in the URL play.
2. **The Apple profile: nothing contradicted, some things unconfirmed.**
   - **Confirmed by Apple's pages:**
     - MP3, ALAC and AAC: the iOS guide's decoder table, and the
       iPhone 15 and Apple TV 4K spec lines.
     - FLAC as a format: both spec lines list it.
     - AC-3 / E-AC-3: listed for HLS, and on both spec lines with no
       container. They stay converted, as AB10 left them: no book uses
       them, and converting is harmless.
     - Neither line lists Opus, Vorbis or WMA.
   - **Still general knowledge**, so the iOS app's first device test
     (Phase 6, or whenever an iPhone is in hand) must check:
     - **`.flac` files.** AVPlayer plays a `.flac` file and seeks in
       it. Apple's pages list FLAC with no container and no OS
       version; FLAC "since iOS 11" is not from an Apple page.
     - **`.wav` files.** AVPlayer plays 16- and 8-bit `.wav`. The
       iPhone line lists no WAV. The Apple TV line lists "WAV", and
       the iOS guide lists linear PCM decoding.
     - **`.m4b` books and AAC/ALAC in `.m4a`.** These play as MP4
       audio. `.m4b` is on no Apple page read.
     - **URLs without an extension.** AVPlayer picks a parser from the
       `Content-Type` when the URL has no extension. The original's
       URL (`/api/v1/stream/{id}?token=…`) has none, and the server
       sends `audio/flac`, `audio/wav`, `audio/mpeg` or `audio/mp4`.
       If AVPlayer refuses one, the app sets the type on its asset, or
       the server adds an extension to the URL path. That would be a
       CL6 contract change. The copy's URL already ends in `.m4a`.
     - **Ogg.** Ogg, Opus and Vorbis really don't play in AVPlayer.
       No Apple page lists them, and Safari 18.4's Ogg support doesn't
       settle it for AVPlayer. If they do play, they could move to
       direct.
   - **Until a device says otherwise, the table stands.** A failure
     found on the device is a one-line move from direct to AAC, plus a
     unit test, as reading 1's correction was.
3. **The canonical names are the six above.**
   - **`firetv`** is an alias of `androidtv` and is answered as
     `androidtv`. D12 makes the TV app the Android TV flavour, so the
     plan, Now Playing and video's playback-info all use one name for
     it. A Fire TV build should send `androidtv`; `firetv` stays
     accepted because the spec line named it.
   - **`tvos`** stays apart from `ios`. The audio profile is the same
     one, but video's profiles and Now Playing tell them apart (D12).
   - **The 400** comes from one function, `playback::audio_client`,
     everywhere. The playlist route's message used to be shorter.
   - **Matching is exact.** A name in any other case is a 400, as a
     typo is (AB10 reading 5).
   - Unit tests: `audio_client_names_and_their_profiles`,
     `audio_plans_name_the_delivery_and_the_canonical_client`.
4. **Every route where a native app plays audio.**
   - **Already decided** (AB10, POD5, POD8): the book detail, the
     episode, the show page and playlist episode entries. Confirmed
     under a device token for all six names.
   - **The gap closed: download manifests.** CL4's manifests listed
     originals only (CL4 reading 3). An iPhone downloading an Ogg book
     for offline would have stored files it can't play, which defeats
     D33 for those books. They now take `?client=`, as above. Without
     a name they are CL4's, unchanged.
   - **Documented limits:**
     - **Book entries in a playlist** carry no tracks, so they have no
       plan. The app opens the book detail to play, which it needs
       anyway for the tracks.
     - **Now Playing's plan** is the one the item's own detail decided:
       the book detail, or the episode route. It is kept 6 hours per
       (profile, item), as AB10 built it. The show page and playlists
       decide without remembering: one list could hold hundreds of
       episodes, and starting a copy for each would mean hundreds of
       ffmpegs. An app that plays straight from a list shows "no plan"
       in Now Playing until it opens the detail.
     - **The plan is per profile, not per device.** A phone and the web
       on one profile, opening the same book, leave the later plan.
       That matters only for Now Playing's card.
     - **Original-file routes** ignore `?client=`, by design: the
       detail or the manifest picks the URL.
5. **The fallback under a token: confirmed, no change.**
   - **The token.** A copy URL carries the same stream token as a
     file's: 6 hours, for that profile and file, and stamped with the
     device token it was minted under. The flow decodes it. It needs no
     `Authorization` header, as a player can't send one.
   - **Revocation.**
     - Revoking the device refuses the copy URL and the file URL alike
       (401).
     - An admin stop of the session refuses every track's copy (401).
       A new detail mints a working one.
   - **Waiting.** A token client waiting on a copy gets the web
     player's `503` with `Retry-After: 2`, then the copy with Range.
   - **Reach.** A token whose profile has no grant gets no copy without
     a stream token. D41 off makes an explicit show's episode a 404
     with a name too, on the episode, its manifest and the show page.
6. **What CL6 must carry into `docs/API-AUDIO.md`.**
   - **The names:**
     - `web`, `ios`, `tvos`, `android`, `androidtv`, with `firetv` as
       an alias answered `androidtv`;
     - exact match;
     - no name gives AB3's / CL4's answer;
     - an unknown name is a 400, with the list in the message.
   - **The table:** the per-profile table above, with *direct*, *copy*
     and *AAC* per pair, plus the rule that a pair is in only when a
     source says it plays on every OS version the profile covers.
     Android's floor is API 21; Apple's is not stated (reading 2).
   - **`plan`:**
     - fields:
       - `action`: `DirectPlay` | `Remux` | `Transcode`;
       - `reason`: `Direct` | `ContainerUnsupported` |
         `CodecUnsupported`;
       - `mode`: `direct_play` | `copy` | `transcode`;
       - `delivery`: `file` | `aac`;
       - `client`: the canonical name.
     - where it appears: on book tracks, episodes (null for one not
       downloaded, `delivery: enclosure`), show-page and playlist
       episodes, and manifest files.
     - `codec` / `container` beside it are the source's.
   - **The fallback:**
     - URLs: `/api/v1/stream/{file_id}/aac.m4a` (a book track) and
       `/api/v1/podcast-episodes/{id}/aac.m4a` (an episode);
     - AAC-LC in MP4 with its index first, served with Range;
     - `503` + `Retry-After: 2` until made;
     - 6-hour stream token in the URL, revoked by device revocation and
       by an admin stop;
     - the first wait is about 40 s per hour of audio (AB10).
   - **The manifests with a profile:**
     - `delivery` and `plan` per file;
     - the copy's size, hash, `.m4a` name and URL;
     - reasons `converting` and `conversion_failed` beside CL4's
       `unavailable`, `not_downloaded` and `changing`;
     - two copies at a time.
   - **The apps' device checks**, readings 1–2: the Android notes (MP3
     index seeking) and the Apple list (`.flac`, `.wav`, `.m4b`, URLs
     without an extension).

   *CL6 (2026-11-30): all six are carried into `docs/API-AUDIO.md`
   (§5, §7.2 and §10). One differs from the code, and the doc follows
   the code: `delivery` on a manifest file is never null (CL6
   reading 1).*

### Contract doc (CL6, written 2026-11-30)

CL6 writes the contract a native audio app is built against:
**`docs/API-AUDIO.md`**. It is a docs task. There is no server change,
no migration, no test and no app code, and format v1 is unchanged. The
doc covers the whole loop the Phase 12 "Done when" names:
- signing in once (CL1);
- the one sync call (CL2);
- playing, with the audio profiles and the AAC fallback (AB10, CL5);
- listening sessions, live and uploaded (AB8, CL3);
- offline: manifests, the progress replay and the session upload (CL4,
  CL5);
- progress, bookmarks, playlists and collections, and what stays on
  the device (D35);
- errors, and the apps' first device checks.

Each part has request and response examples.

**How it was checked.**
- **Against the code.** Every route, field, enum value, status and
  message in the doc was read against `crates/server/src/` (`devices`,
  `auth`, `sync`, `listening`, `offline`, `playback`, `audiobooks`,
  `podcast_api`, `playlists`, `bookmarks`, `collections`, `error`) and
  `crates/playback/src/lib.rs`.
- **Against a private instance.** The examples were run against a
  private loopback instance of `main` (60869c3), with its own
  throwaway Postgres 17 and synthetic ffmpeg fixtures: a two-track
  Ogg/Opus book and an MP3 book. What was run, all under a device
  token:
  - the two-step sign-in and `me`;
  - the 401s: off the allowlist, a malformed token, a non-Bearer
    header, no credential, and after sign-out;
  - the 400s: unknown and empty `?client=`, a garbage cursor, an
    unknown `tz`;
  - a reset sync, a delta sync and a no-op sync, with the bookmark
    tombstone;
  - a book detail for `ios` and `firetv`;
  - the AAC copy: 503 with `Retry-After: 2`, then 206 with Range, with
    no `Authorization` header;
  - a manifest `converting`, then ready for `ios`, and without a name;
  - the replay: `stale` against newer online progress, `applied`,
    `rejected`, and `unchanged` on retry;
  - the framework's 422 / 400 / 415;
  - live start / progress / stopped;
  - an upload with `created`, `rejected` and `unchanged` on retry;
  - a bookmark's 201 / 200 / 204 / 404;
  - sign-out revoking the token, and the minted URL then refused with
    a cookie beside it.

  Podcast episodes were checked in code only: a feed fixture was not
  worth it for a docs task, and the flows cover them. The instance and
  its database were removed afterwards. The live test instance was not
  touched.
- **No token value** appears in the doc. Examples use `<redacted>`, and
  passwords appear as `…`.

#### Readings made in CL6 — for the owner's veto

What the check turned up, and what the doc leaves open. None is a code
change here: where the code and the spec differ, the doc follows the
code and the spec text above is left as written, with a pointer.

1. **A manifest file's `delivery` is never null.** CL5's text ("Each
   file gains `delivery` … and `plan`, both null without a name") is not
   what the code does. `ManifestFile.delivery` is a plain string, so
   without `?client=` it is `"file"`; only `plan` is null. This was
   confirmed on the private instance.
   - *The doc says:* always present, `file` when no name was sent.
     That is also true, since an unnamed manifest lists originals.
   - *If vetoed:* make it `Option<&str>` and `null` without a name, a
     one-line change plus the flow's assertion. That change would come
     before an app depends on it.
2. **The framework's own rejections are plain text, not the JSON error
   shape.** A body that isn't JSON (400), has no JSON content type
   (415), or has a missing or mistyped field (422) is answered by
   axum's `Json` extractor in `text/plain`, e.g. "Failed to deserialize
   the JSON body into the target type: progress[0]: missing field
   `position_ms` …". `error.rs` says "API errors are always JSON". The
   statuses match CL3's and CL4's spec, but the body doesn't.
   - *The doc says:* branch on the status, never parse these bodies.
   - *For the review/fix loop, not done here:* a JSON rejection wrapper
     (axum's `WithRejection`, or a custom extractor) would make them
     `{"error": {"code": "bad_request" | "unprocessable", …}}`. That is
     additive for clients that branch on the status. Not a bug in
     behaviour, so not fixed in a docs task.
   - **Fixed in the review/fix loop (2026-12-02).** A middleware
     (`error::json_rejections`) re-sends every plain-text 4xx under
     `/api/` in the JSON error shape, with the same status:
     - 400 is `bad_request`;
     - 415 is `unsupported_media_type`;
     - 422 is `unprocessable`.

     The framework's sentence becomes the `message`. No Parlour
     handler answers a 4xx in plain text, so only the framework's are
     touched. The same fix covers malformed path and query values
     (LTV9 discrepancy 3). `docs/API-AUDIO.md` §1 and §9 now say the
     shape holds. This is additive under reading 9's stability rule:
     the statuses are unchanged.
3. **"One sync call" covers what D35 syncs, not the catalog.** The feed
   carries progress, bookmarks, playlists, collections (as book ids),
   shows, episodes, sessions and stats. It carries **no books** (CL2
   reading 5).
   - **What that means for an app.**
     - A book added on the server while the app was away isn't
       announced. The app learns of it from `GET /audiobooks`.
     - A book removed leaves only its progress and bookmark tombstones,
       or a 404 when the app next asks for it.
     - Book ids in the feed (progress, playlists, collections) that the
       app doesn't hold need a `GET /audiobooks/{id}`.
   - *The doc says:* exactly that (§4.4). So "everything it needs in one
     sync call" holds for the listener's state. The book catalog is a
     separate read, as CL2 chose.
   - *If vetoed:* a `books` list (or book tombstones) in the feed, keyed
     as shows are. That would be a CL2 change.
4. **A converted track's `size_bytes` in the book detail is the
   original's.** When `?client=` sends a track to its AAC copy, the
   detail's `stream_url` and `content_type` (`audio/mp4`) describe the
   copy, but `size_bytes`, `container` and `codec` stay the source's.
   The copy's size is known only once it is made, and the manifest
   carries it.
   - *The doc says:* so, in §5.3, and that the manifest has the copy's
     size and hash. An app sizing a download uses the manifest.
   - *If vetoed:* the detail could give the copy's size when the copy
     exists, at the cost of a `stat` per track.
5. **A failed conversion on the stream URL is a generic 500.**
   `serve_audio_fallback` returns `AppError::Internal("this track could
   not be converted to AAC")`, and `error.rs` hides `Internal`
   messages. A player therefore sees 500 `internal_error`,
   "something went wrong on the server". The manifest says
   `conversion_failed`, but the stream route doesn't tell a failed copy
   from any other server error.
   - *The doc says:* a 500 on an `aac.m4a` URL means the copy can't be
     made; check the manifest.
   - *For the review/fix loop, if wanted:* a distinct status or code
     (e.g. 422 or 500 `conversion_failed`). Not changed here.
   - **Fixed in the review/fix loop (2026-12-02): 500
     `conversion_failed`**, with the message "this file could not be
     converted to AAC" (`AppError::ConversionFailed`).
     - **Why not 422:** the request is fine. It is the server's own
       file that ffmpeg can't read, and 422 would blame the client.
     - **Why it's additive:** keeping the 500 means an app that
       branched on the status sees no change, so this is a new code
       under reading 9's rule. Before, it read "something went
       wrong".
     - `docs/API-AUDIO.md` §5.6, §7.2 and §9 say so.
6. **The CL1 allowlist table above is out of date; the doc lists the
   code's.** "Device tokens (CL1)"'s table predates CL3's upload and
   CL4's routes. `BEARER_ROUTES` also holds:
   - `POST /listening/sessions`;
   - `GET /audiobooks/{id}/download` and
     `GET /podcast-episodes/{id}/download`;
   - `POST /sync/progress`.

   CL3's and CL4's own sections say so, and the table is left as CL1
   wrote it.
   - **A related fact the spec doesn't state.** Step 1 of the app
     sign-in (no `profile_id`) answers the account's **real**
     `is_admin` (`UserDto::from`). Only step 2 and `GET /auth/me` under
     the token say `false`. The doc tells apps not to read step 1's
     flag as the token's powers.
   - *If vetoed:* step 1 could answer `false` as well, a one-line
     change.
7. **The "Done when" walkthrough is coverable from the doc alone**,
   with one part that still needs a device.
   - **Covered and settled by the server:**
     - signing in once (§3);
     - one sync after a week offline (§4, with reading 3's catalog
       caveat);
     - pushing progress back under the newer-client-time rule, so a
       week-old phone can't rewind newer progress (§7.3);
     - uploading sessions (§7.4) and bookmarks (§8.2).

     The private-instance run did exactly this sequence under one
     token: a newer online `PUT`, a week-old replay answered `stale`
     with the newer progress, then a delta sync carrying the newer
     progress, the applied replay and the uploaded session.
   - **Leans on a device:** step 4, downloading files the device really
     plays. The profile table rests on vendor pages, not devices (CL5
     readings 1–2; reading 8 here). Sync and progress don't depend on
     it.
8. **What the doc leaves open because the server doesn't settle it.**
   - **The Android app's floor.** The profile covers API 21. FLAC is
     converted because Media3 needs API 27 for it. The household
     sticks' Fire OS versions (TODO R5) and the app's floor (Phase 3)
     are still open.
   - **Apple's floor.** No Apple page read gives OS versions for these
     formats.
   - **The Apple device list.** `.flac`, `.wav`, `.m4b`, and URLs
     without an extension.
     - If AVPlayer won't take an extension-less original, either the
       app sets the type on its asset (no server change), or the server
       adds an extension to the path.
     - The second is a **contract change** to `API-AUDIO.md`. It is not
       decided here.
   - **The Android checks.** FLAC below API 27, Ogg on the household
     Fire OS, extension-less URLs, and `FLAG_ENABLE_INDEX_SEEKING` for
     VBR MP3 books.
   - These are §10 of the doc, the apps' first device tests.
9. **Stability and guidance, the doc's own wording.**
   - **Stability.** The doc calls itself contract version 1 under
     `/api/v1`. It says additive changes (fields, open enum values,
     routes) may come without notice, so clients ignore unknown
     fields. Removing, renaming or changing a status's meaning needs a
     new contract and a DECISIONS entry. That is a reading of
     ARCHITECTURE's "`/api/v1`" and Phase 12's "no v2 the day a native
     client lands", not a new decision.
     - *If vetoed:* a version field or header, and a stricter change
       rule.
   - **Guidance, not server rules.** Two suggestions in the doc are
     marked as reasonable practice, with nothing on the server
     enforcing them:
     - writing progress every 10–30 s and on pause or stop;
     - asking for the next track's copy before it is needed.

     The rules the server does enforce are given as rules: the 90 s
     live window, the hour's timeout, and the 6 h stream token.

---

## Interplay with other phases

- **Export bundle (Phase 8).** The new tables (`book_chapters`,
  `book_progress`, and later the podcast tables) are tables D14
  doesn't list. Whether and how the bundle carries them follows the
  owner's still-open **D25** for XFER1. Nothing in Phases 10–12
  decides it.
  *2026-11-24:* **D25 is decided** (recent searches and the Activity
  feed are in the bundle; hashes may sit in a plain zip), which
  **unblocks the XFER chain** — XFER1 (the bundle spec) can start,
  then XFER2–XFER8 in order. No XFER work is started by this
  update. D25 did not cover the audio tables. By D14's split,
  `book_progress` is per-profile state like watch history, and
  `book_chapters` is rebuilt by every scan, so the natural XFER1
  proposal is to carry the former under `user_data` and skip the
  latter. That is XFER1's to propose and the owner's to confirm,
  not decided here.
  *2026-11-24 (XFER1):* the proposal is written up in
  `docs/IMPORT-EXPORT.md` §9, with the exact shape
  (`user_data.json` → each profile's `books[]`), and waits for the
  owner's yes; format v1 carries neither table until then.
  Audiobook *items* are ordinary catalog rows and are already in
  the bundle's `catalog.json`.
  *2026-11-26 (POD1):* `podcasts` and `podcast_episodes` are left out
  of format v1 (`coverage.rs`); their place in the bundle is later
  work. Episode progress rows sit in `book_progress`, so they follow
  its open proposal (D36) and are not carried.
  *2026-11-29 (CL1):* `device_tokens` is left out of format v1
  **unconditionally**. A token hash is a credential and never travels,
  whatever D36 decides ("Device tokens (CL1)").
  *2026-11-29 (CL2):* `sync_tombstones` is left out of format v1. Sync
  state never travels, and every app resyncs from scratch against a new
  host. `listening_sessions` gained `updated_at` and stays *Proposed*.
  Format v1 is unchanged ("One sync endpoint (CL2)").
  *2026-11-30 (CL4):* `offline_file_hashes` (the download manifests'
  hash cache) is left out of format v1: a cache, rebuilt from the files
  on the new host. The replay writes `book_progress` through existing
  columns. Format v1 is unchanged ("Offline (CL4)").
  *2026-11-30 (CL5):* no new table. The AAC copies' hashes join
  `offline_file_hashes`, which is already left out. Format v1 is
  unchanged ("Audio capability profiles (CL5)").
- **Sidecars (Phase 8, D14).** ABS-style `metadata.json` /
  `desc.txt` / `reader.txt` next to books are a possible metadata
  input (D30). Writing sidecars into audiobook folders needs the
  same per-library opt-in as video.
- **Compat (Phase 5).** X2 is reframed by D26. If built, it is a
  view over Phase 10's tables and never owns data (ARCHITECTURE §10).
  *2026-11-24: D26 — X2 is cancelled.*
- **Client order (D12).** Whether audio pulls the iOS app ahead of
  Android is **D34**. *2026-11-24: no ABS equivalent; deferred until
  the owner asks. D12's order stands.*
