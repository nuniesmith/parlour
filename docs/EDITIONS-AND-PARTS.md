# Editions, parts and episode numbering: design (2026-12-22)

Review M7. All five build steps are built: episode names, several episodes in
one file, titles that start with a number, dates, running numbers, the
correction of existing titles, and editions and parts on the server, the web
and in the apps (D116, D117, D134, D157 to D160). The owner said to go ahead on
2026-12-25, so questions 1 and 3 follow the recommendations here. Base:
`7a4d649` on main.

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
existing titles to them with their history. Editions, parts and dates
wait until the library has them. Files that name no
episode stay visible, because leaving them out would hide playable
files. This replaces question 3's recommendation and the build order
below.

## Questions for the owner

1. **Is an edition a choice on one title, or a title of its own?**
   Recommended: a choice on one title. *Blade Runner* appears once, with
   Final Cut and Director's Cut under Play. Watched state, favourites and
   requests then belong to the film. The alternative shows a poster per
   edition, each with its own watched state. *Settled 2026-12-25: a choice
   on one title.*
2. **Is a file holding episodes 1 and 2 one entry or two?** Answered
   2026-12-23: one entry, "Episodes 1–2", which marks both watched. Two
   entries would share a file, a resume position and the skip times, and
   nearly every query that joins files to items would change.
3. **What happens to a file in a Shows library that names no episode?**
   *Settled 2026-12-25: it stays, as a film inside Shows.* Leaving it out
   would hide something that plays.
4. **May the next scan correct titles that already exist?** Answered
   2026-12-22: yes, moving their history (see "Existing titles").

## What happened before

A scan of made-up files with these names, on a throwaway database, before
D116 and D134. Rows 1, 2, 3, 4 and 8 are fixed since:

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

The last row had its own cause: the parser took any folder that started
with a number for a season, so `24 (2001)` and `1917 (2019)` were never used
as titles.

## Storage

These columns, and no new tables. All exist.

| Column | Holds |
|---|---|
| `media_files.edition` | "Final Cut"; null for the plain film (D158) |
| `media_files.version_key` | The path without its part number. Files that share it are one version; null for a whole film (D159) |
| `media_files.part_index` | 1, 2, …; null for a whole film |
| `media_files.parse_version` | Which parser read the name, as `probe_version` does for ffprobe |
| `media_items.episode_number_end` | The last episode in the file; null for one episode |
| `media_items.aired_on` | The date in the file's name; null for every other item |
| `user_data.file_id` | The file last played, so resume returns to that version |

The export format doesn't change. Files are already left out of
bundles, and the next scan reads the new item columns from file names.
`bundle/coverage.rs` must list each new column as left out.

## Reading names

- **Editions** (built, D158) come from `{edition-…}` anywhere in the file
  name, or, for a film, from a known phrase after the year: Director's Cut, Final Cut,
  Theatrical, Extended, Unrated, IMAX. Text we don't know stays in the
  title, as now. Requiring the year keeps the film *Final Cut (2022)*
  whole.
- **Parts** (built, D159) are `cdN`, `dvdN`, `discN`, `partN` or `ptN` after the year
  or the episode number. They count only when the same folder has part 1
  and part 2 of the same film or episode. This keeps *Dune Part Two
  (2021)*, and a two-part story spread over episodes 7 and 8, as they are.
- **Several episodes** (built, D134): `S01E01E02`, `S01E01-E02` and
  `S01E01-02`, when the second number is higher. `S01E05-1080p` stays one
  episode.
- **Numbers over 999** (built, D134): episode numbers may have four digits.
- **Dates** (built, D157), in Shows libraries, year first: season is the year
  and episode is month and day, so 5 March 2024 is season 2024, episode 305.
  That sorts correctly in Next Up without new rules. Screens show the date.
  `S01E02` in the name wins.
- **Season and episode in one number** (built, D116): inside a `Season 1`
  folder, `Show - 101 - Title` is season 1, episode 1.
- **Running numbers** (built, D157), in Shows libraries: any other
  `Show - 101 - Title`, and `[Group] Show - 101v2`, become episode 101 of the
  folder's season, or of season 1. They have two to four digits. A year is
  never read as a running number. When the name also has `S01E02`, that wins.
- **Folders** (built, D134): only `Season N`, `SN`, `Specials`, and a bare
  number inside a show's folder are seasons.

Metadata for dated episodes matches on air date. For running numbers it
uses the provider's episode with that number, and otherwise keeps the
file's title. TVDB lists an absolute order for some shows; whether our
client can read it is unverified.

## Playback

**Choosing** (built, D158). The item page lists editions beside Play when there is
more than one. Playback-info takes an optional `file_id` and answers 404
if that file isn't the item's. Without it, the server uses the version
last played, then the plain edition, then the first by path.

**Quality is never offered** (D46; built, D158). Between a 4K and a 1080p
copy of the same edition, the server picks the largest picture the device
plays without converting, and otherwise the first by path. It doesn't weigh
the upload limit: away from home, the larger copy may be converted.

**Resuming** (built, D158). The position belongs to the title, as now. Another copy of
the same edition resumes there. A different edition starts from the
beginning, and its position replaces the old one once it plays.

**Downloads** (built, D160). A phone keeps the edition that is chosen when
Download is tapped, one per film, and names its file when it sends a place
reached offline.

**Parts** (built, D159). The saved position covers the whole film. The server adds the
part's start to what a player reports, using the `file_id` that players
already send, and opens the part that holds the resume point. "Watched"
is measured against the full length. Playback-info adds `next_part`,
which the web player and the apps (D160) open as they open the next episode,
with `file_id` and `part`. **An older app still works:** it stops after part 1, and Play then opens
part 2. If a part's length is unknown, parts play one at a time without
a combined position.

**Skip buttons.** Intro and credits times are stored per title and come
from one file. They're sent only when the chosen file's length is within
two seconds of that file's, and never for parts.

**One rule for "the file".** Playback, segment detection, fingerprints,
the segment editor, pre-conversion and sidecars take it from one SQL
function, `parlour_main_file` (built, D158), so they can't disagree. Playback
starts from the same order and may choose another edition or copy.

**Next Up** (built, D134) compares against `episode_number_end`, so 1–2
leads to 3.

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

**Built (D134), for the other names the parser reads better now.** A film,
or a show whose folder's year was missed, is renamed in place and keeps
everything. An unmatched one is looked up again. Shows that ended up
together under no title are separated file by file, as above; a rating or
favourite on that untitled show is lost. A file holding several episodes
keeps its item, and an unmatched one takes the better title.

**Back up the database before starting an image that has this.** The
nightly scan or the file watcher can run the first such scan unasked. An
older export restored afterwards still holds the old films: matched ones
are found by provider ID, but unmatched ones return as unavailable
duplicates.

## Build order

Each step is one PR with tests on a fresh database.

1. **Read names again, and fix the plain errors.** Built (D116, D117,
   D134). The web and the apps show "1–2".
2. **Dates and running numbers.** Built (D157).
3. **Editions** on the server and web. Built (D158). *Done when* each edition plays,
   resume returns to the one last played, and skip times from one never
   show on a longer one.
4. **Parts** on the server and web. Built (D159). *Done when* finishing part 1 doesn't
   mark the film watched, and a client that ignores `next_part` resumes
   in part 2.
5. **Editions and parts in the apps.** Built (D160). This changes `mobile-api.yaml`, so
   merging it uploads a TestFlight build. Steps 1–4 don't.

**Count first.** How much of this the real library needs is unknown (R2
is still open). A read-only query that returns only counts can reorder
steps 2–4, or drop one.

## Not included

A manual merge or split button, DVD and Blu-ray folder structures,
audiobook editions (settled separately), and converting running numbers
to seasons through an outside mapping list. Trailers and extras came
later (D188).
