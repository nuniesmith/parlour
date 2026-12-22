# Editions, parts and episode numbering: design (2026-12-22)

Review M7. **Editions, parts and dates are a proposal.** The parser shapes
marked "Parser reads it" below and the move of existing films (question 4,
D117) are built. Questions 1 to 3 wait for the owner. Base: `7a4d649` on main.

**Recommendation:** keep one title per film or episode and let it hold
several files. A viewer picks an edition; the server picks between
copies of the same edition. Parts play as one film. Files that carry a
date or a running number become episodes instead of films.

## What the real library holds (counted 2026-12-22)

177 films and 7,215 show files. **803 show files are stored as films**,
each its own title, so they play but have no season, episode or Next Up:

| Shape | Files | State |
|---|---|---|
| `Season 2024/Show - S2024E05 - Title` | 391 | Parser reads it |
| `Show S01 E05 …`, `S01E 05` | 213 | Parser reads it |
| `Show - Season 1/Show - 101 - Title` | 164 | Parser reads it: season 1, episode 1 (D116) |
| `Show Season 1/Episode 5` | 26 | Parser reads it |
| Others | 9 | No episode number seen |

No year-first dates and no episode numbers of 1000 or more turned up.
Two files hold several episodes. Twelve films name an edition, but no
film has a second file. Six show titles have two files.

**So the order changes:** the episode shapes above first, then moving
existing titles to them with their history. Editions, parts, dates and
four-digit episodes wait until the library has them. Files that name no
episode stay visible, because leaving them out would hide playable
files. This replaces question 3's recommendation and the build order
below.

## Questions for the owner

1. **Is an edition a choice on one title, or a title of its own?**
   Recommended: a choice on one title. *Blade Runner* appears once, with
   Final Cut and Director's Cut under Play. Watched state, favourites and
   requests then belong to the film. The alternative shows a poster per
   edition, each with its own watched state.
2. **Is a file holding episodes 1 and 2 one entry or two?**
   Recommended: one entry, "Episodes 1–2", which marks both watched. Two
   entries would share a file, a resume position and the skip times, and
   nearly every query that joins files to items would change.
3. **What happens to a file in a Shows library that names no episode?**
   Recommended: leave it out of the library and list it for the admin.
   Today it becomes a film inside Shows.
4. **May the next scan correct titles that already exist?** Answered
   2026-12-22: yes, moving their history (see "Existing titles").

## What happens today

A scan of made-up files with these names, on a throwaway database:

| Files | Result |
|---|---|
| Three `Daily Show - 2024-03-0N - ….mkv` in `Daily Show (1996)/Season 2024` | **One film**, "Daily Show", holding all three files |
| `Anime Show - 101 - …`, `- 102 - …` in `Anime Show (2010)/Season 01` | Season 1, episodes 1 and 2 (D116) |
| `S01E01E02`, `S01E03-E04`, `S01E05-06` | The first episode only, titled "E02 - Double" and so on |
| `S21E1001 - Title` | Episode **100**, titled "1 - Title" |
| `S01E07 - pt1`, `- pt2` | One episode with two files |
| `Some Movie (2019) - cd1`, `- cd2` | Two films |
| Plain, `{edition-Final Cut}` | One film with two files |
| `Blade Runner (1982) - Director's Cut` | A second film |
| `24 (2001)/Season 01/S01E02.mkv` | A series with **no title** |

**A title with several files only ever plays the first.** Playback-info
takes the first available file by path and has no way to ask for another
(`server/src/playback.rs`, `playback_info`). So the second and third
*Daily Show*, `pt2` and the Final Cut can't be played at all.

The last row has its own cause: `season_from_folder` takes any folder
that starts with a number for a season, so `24 (2001)` and `1917 (2019)`
are never used as titles.

## Storage

One migration adds these columns. No new tables.

| Column | Holds |
|---|---|
| `media_files.edition` | "Final Cut"; null for the plain film |
| `media_files.version_key` | The file name without its part number. Files that share it are one version |
| `media_files.part_index` | 1, 2, …; null for a whole film |
| `media_files.parse_version` | Which parser read the name, as `probe_version` does for ffprobe |
| `media_items.episode_number_end` | The last episode in the file; null for one episode |
| `media_items.numbering` | `season`, `absolute` or `date` |
| `user_data.file_id` | The file last played, so resume returns to that version |

The export format stays at version 4. Files are already left out of
bundles, and the next scan reads the new item columns from file names.
`bundle/coverage.rs` must list each new column as left out.

## Reading names

- **Editions** come from `{edition-…}` anywhere in the file name, or
  from a known phrase after the year: Director's Cut, Final Cut,
  Theatrical, Extended, Unrated, IMAX. Text we don't know stays in the
  title, as now. Requiring the year keeps the film *Final Cut (2022)*
  whole.
- **Parts** are `cdN`, `dvdN`, `discN`, `partN` or `ptN` after the year
  or the episode number. They count only when the same folder has part 1
  and part 2 of the same film or episode. This keeps *Dune Part Two
  (2021)*, and a two-part story spread over episodes 7 and 8, as they are.
- **Several episodes:** `S01E01E02`, `S01E01-E02` and `S01E01-02`, when
  the second number is higher. `S01E05-1080p` stays one episode.
- **Numbers over 999:** episode numbers may have four digits.
- **Dates**, in Shows libraries: season is the year and episode is month
  and day, so 5 March 2024 is season 2024, episode 305. That sorts
  correctly in Next Up without new rules. Screens show the date.
- **Season and episode in one number** (built, D116): inside a `Season 1`
  folder, `Show - 101 - Title` is season 1, episode 1.
- **Running numbers**, in Shows libraries: any other `Show - 101 - Title`,
  and `[Group] Show - 101v2`, become episode 101 of the folder's season,
  or of season 1. A year is never read as a running number. When the name
  also has `S01E02`, that wins.
- **Folders:** only `Season N`, `SN`, `Specials`, and a bare number inside
  a show's folder are seasons.

Metadata for dated episodes matches on air date. For running numbers it
uses the provider's episode with that number, and otherwise keeps the
file's title. TVDB lists an absolute order for some shows; whether our
client can read it is unverified.

## Playback

**Choosing.** The item page lists editions beside Play when there is
more than one. Playback-info takes an optional `file_id` and answers 404
if that file isn't the item's. Without it, the server uses the version
last played, then the plain edition, then the first by path.

**Quality is never offered** (D46). Between a 4K and a 1080p copy of the
same edition, the server picks the largest picture the device plays
without converting, and otherwise the first by path.

**Resuming.** The position belongs to the title, as now. Another copy of
the same edition resumes there. A different edition starts from the
beginning, and its position replaces the old one once it plays.

**Parts.** The saved position covers the whole film. The server adds the
part's start to what a player reports, using the `file_id` that players
already send, and opens the part that holds the resume point. "Watched"
is measured against the full length. Playback-info adds `next_part`,
which the web player opens as it opens the next episode. **Apps we
don't update still work:** they stop after part 1, and Play then opens
part 2. If a part's length is unknown, parts play one at a time without
a combined position.

**Skip buttons.** Intro and credits times are stored per title and come
from one file. They're sent only when the chosen file's length is within
two seconds of that file's, and never for parts.

**One rule for "the file".** Playback, segment detection, fingerprints,
the segment editor, pre-conversion and sidecars each repeat "first by
path". They move to one SQL function, so they can't disagree.

**Next Up** compares against `episode_number_end`, so 1–2 leads to 3.

## Existing titles

**Built (D117), for films whose names give an episode.** The scan skips
files whose size and date haven't changed, so a better parser alone would
fix nothing already in the library. A file whose `parse_version` is old
has its name read again, without a new probe.

When a film's file turns out to be an episode, one transaction moves the
file and the film's history, and deletes the film once it has no files:

- **Moved:** position, watched mark, play count, favourites, activity,
  playback measurements, skip times set by hand, and the date added.
- **Made again:** artwork, cast, matches and recommendations.
- **Left behind:** ratings, because only films and shows can be rated.
  Playlists and collections hold no films or episodes.
- **Two histories meeting:** the later position wins; a watched mark or
  favourite on either stays; plays are added.
- **One film splitting up:** the history goes to the first file, the only
  one that could have played.

**Back up the database before starting an image that has this.** The
nightly scan or the file watcher can run the first such scan unasked. An
older export restored afterwards still holds the old films: matched ones
are found by provider ID, but unmatched ones return as unavailable
duplicates.

## Build order

Each step is one PR with tests on a fresh database.

1. **Read names again, and fix the plain errors.** `parse_version` and
   the move above are built. Left: four-digit episodes, numeric folder names, and several
   episodes in one file. *Done when* a second scan changes nothing, and
   progress on a moved title survives.
2. **Dates and running numbers**, and the list of files left out. *Done
   when* three dated files are three episodes, each plays, and Next Up
   follows the dates.
3. **Editions** on the server and web. *Done when* each edition plays,
   resume returns to the one last played, and skip times from one never
   show on a longer one.
4. **Parts** on the server and web. *Done when* finishing part 1 doesn't
   mark the film watched, and a client that ignores `next_part` resumes
   in part 2.
5. **The edition choice in the apps.** This changes `mobile-api.yaml`, so
   merging it uploads a TestFlight build. Steps 1–4 don't.

**Count first.** How much of this the real library needs is unknown (R2
is still open). A read-only query that returns only counts can reorder
steps 2–4, or drop one.

## Not included

A manual merge or split button, extras and trailers, DVD and Blu-ray
folder structures, audiobook editions (settled separately), and
converting running numbers to seasons through an outside mapping list.
