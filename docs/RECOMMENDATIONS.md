# Per-profile recommendations: design (2026-12-12)

Phase 4's recommendations (D10; tasks REC1–REC5 in `TODO.md:489-519`).
Base: `18259e9` on main. D10 is decided and frames everything here:

- content-based, plus TMDB's own recommendation and similar edges;
- scored in SQL, per profile;
- no collaborative filtering and no ML in v1;
- every personalised row names its seed.

This document turns REC1–REC5 into a buildable design, checked
against what the code stores today. Where it changes a REC detail it
says so. New choices are **proposals** until recorded in
DECISIONS.md.

**Decided 2026-12-12 (D50):** the owner answered §10's questions:
- thumbs up/down and "Not interested" on item pages and tiles;
- profiles strictly separate, with no household row;
- D10 kept for v1, with §9's ideas parked.

D49 places this work after the streaming stages. Everything else
here, the weights included, stays a proposal for the build PRs to
confirm or tune. The tasks are REC1–REC7 in TODO.md, Phase 4.

## 1. "Netflix-style" at household scale

Netflix's home screen is personalised rows, ranked per member, with
explanations ("Because you watched…") and thumbs feedback. The
engine behind it learns from millions of members' viewing, and with
2–10 profiles that engine has nothing to learn from (D10).

Parlour keeps the experience and swaps the engine. Each profile's
rows come from what that profile watched, finished, rewatched,
favourited, abandoned or rated, decayed over time. So the rows change
as the profile's taste changes, and two profiles on one account see
different homes.

## 2. Implementation status

REC1 and REC2 (D97) implement the inputs in §3.1–2. The background worker
uses the configured TMDB client and never writes catalog edits during
backfill. `tmdb_recommendations` holds ranked arrays, `tmdb_edges` expands
them with one-based ranks and `tmdb_trending` holds movie and series IDs
for each window. `profile_affinity` is replaced in one transaction per
profile. REC3 scores candidates in the same transaction. REC4 groups the
new rows under Recommendations in Home Screen preferences. New profiles
can select up to five visible genres. Select again to remove a choice.

### Before REC1 (design baseline)

- **"More like this"** on an item page lists:
  - top-level items in the same library that share a genre;
  - ordered by vote average;
  - the top 12;
  - filtered by the profile's library grant and rating cap.

  (`crates/server/src/catalog.rs:285-299`.) It's the same for every
  profile.
- **The home rails** are:
  - Continue Watching, Next Up, Recently Added;
  - the library tiles, and Latest per library (`crates/server/src/discover.rs:1-10`);
  - the audiobook shelves.

  Each profile orders and hides rails itself. A newly added rail id
  appears, visible, at the end of every profile that has a stored
  order (`crates/server/src/profiles.rs:39-64`).
- **Per-profile signals already stored** in `user_data`:
  - `position_ms`, `duration_ms`, `played`, `is_favorite`,
    `last_played_at` (`migrations/20261110050000_user_data.sql:10-21`);
  - `play_count` (`migrations/20261110060000_play_count.sql`).
- **Item features already stored:**
  - `genres`, `vote_average`, `year`, `runtime_minutes`,
    `content_rating`, and TMDB, TVDB and IMDb ids
    (`migrations/20261110030000_catalog.sql:43-63`,
    `migrations/20261110040000_metadata.sql:20-27`);
  - people, with role and billing order (`item_people`).
- **The rating cap is enforced inside SQL** with
  `parlour_rating_allows(a.max_rating, i.id)` (e.g. `catalog.rs:291`).
  Every recommendation query reuses it.
- **Missing:**
  - **TMDB keywords and `vote_count`.** The TMDB details call
    appends only credits, external ids, release dates, content
    ratings and images (`crates/metadata/src/tmdb.rs:333-334`).
  - **TMDB recommendation and similar edges** (REC1).
  - **Any feedback control:** no thumbs and no "not interested".
  - **Any personalised rail.**

## 3. The algorithm (v1, within D10)

### 3.1 Interest: what a profile thinks of an item

These are REC2's weights, derived from `user_data`. Ratios use
`position_ms / duration_ms`.

| Signal | Rule | Weight |
|---|---|---|
| Completed | `played`, or ratio ≥ 0.85 | +3 |
| Favourite | `is_favorite` | +3 |
| Rewatch | `play_count` ≥ 2 | +2 |
| Partial | 0.20 ≤ ratio < 0.85 | +1 |
| Abandoned | ratio < 0.20 after ≥ 5 min watched, **and untouched for 14 days** | −2 |
| Thumbs up / down | explicit (§5; D50) | +3 / −5 |
| Not interested | explicit (§5; D50) | −5, and the item is never shown again |

- **Recency decay:** each item's interest is multiplied by
  `0.5^(age_days/180)`, as REC2 has it. Age runs from the item's
  `last_played_at`, or from the feedback time.
- **Change from REC2:** "untouched for 14 days" is added, so a film
  being watched in two sittings isn't penalised.
- **Series:** episodes roll up to their series. The series' interest
  is the best episode signal plus `0.5·log2(1 + episodes completed)`.
  A binge counts for more than one episode. Recommendations are made
  at series level, never per episode.

### 3.2 Affinity: what a profile likes

For each feature `f` (a genre, a person or a keyword), the profile's
affinity sums the interest of the items that carry `f`. Each item's
contribution is weighted, and the sum is scaled by `f`'s rarity:

`affinity(f) = Σ interest(item) × weight(f, item) × ln(1 + N / items_with(f))`

- **The rarity term** is the change from REC2. It's an IDF over the
  catalogue the profile can see. Without it "Drama" dominates every
  profile simply because most titles carry it.
- **People weights:** the top 3 billed cast 1.0, cast 4–5 0.5, deeper
  cast 0, and directors and creators 1.0.
- **Normalisation:** each kind (genre, person, keyword) is scaled to
  [−1, 1], so the weights in §3.3 compare like with like.

### 3.3 Score: how well a candidate fits

These are REC3's weights. Each term is a value in [0, 1] (the genre
term can go below 0):

`score = 3.0·G + 2.0·P + 1.0·K + 2.5·E + 0.5·Q`

| Term | Meaning | Change from REC3 |
|---|---|---|
| G | Mean genre affinity over the candidate's genres | Mean, not sum, so many-genre titles aren't favoured |
| P | Sum of the top 3 people affinities, capped at 1 | — |
| K | Sum of the top 5 keyword affinities, capped at 1 | — |
| E | TMDB edges into the candidate from the profile's top-20 interest items. Each edge counts that item's interest × 1.0 for a recommendation or 0.6 for a similar, decaying with the edge's rank; capped at 1 | — |
| Q | Quality prior: a Bayesian average `(v·R + m·C)/(v + m)`, where R is the vote average, v the vote count, C the catalogue mean and m = 200 | Replaces "vote average × log vote count", which mostly rewards popularity. Needs `vote_count` (§4) |

- **The in-library boost** (+0.5 in REC3) applies only where
  not-in-library titles are mixed in, which means Discover (REC5).
  Home rows hold library items only.
- **Excluded from every row except where noted:**
  - played items (they go in "Watch it again" only);
  - items in progress (Continue Watching has them);
  - thumbs-down and not-interested items;
  - unavailable items;
  - items outside the profile's grants or rating cap, filtered in
    the query.

### 3.4 Re-ranking

The SQL scores, per D10. A small, pure Rust function then re-orders
the top 100 candidates for each row:

- **Diversity:** maximal marginal relevance (λ = 0.7, Jaccard over
  genres and people), so a row isn't 12 near-copies.
- **Exploration:** one slot in eight goes to a high-Q title outside
  the profile's top five genres. It lets taste drift instead of
  locking in.
- **A mix of kinds:** no more than two-thirds of a mixed row is
  movies, or series.

### 3.5 The rows

| Row | Contents | Personalised? |
|---|---|---|
| **Top Picks for {profile}** | The top 20 after re-ranking. Shown only with ≥ 5 positive-interest items (§3.6) | Yes |
| **Because you watched {X}** (2–3 rows) | Seeds: high interest × recency in the last 90 days, with different primary genres. Candidates are X's TMDB edges plus close feature matches, ordered by score | Yes, seeded |
| **More like this** (item page) | The item's TMDB edges and feature overlap, re-ranked by the viewing profile's score. Replaces today's genre-only list | Yes |
| **Watch it again** | Completed, high-interest items last watched over 6 months ago | Yes |
| **New for you** | Added in the last 30 days, scoring above the profile's median | Yes |
| **{Genre} you haven't seen** (1–2 rows) | The profile's top genres by affinity, unplayed titles only | Yes |
| **Trending** | TMDB trending (day/week) that is in the library; labelled as global | No, filtered only |

New rail ids join `HOME_RAILS` after `next_up`:

- profiles that never reordered their rails get them there;
- profiles with a stored order get them at the end, as the rail
  mechanism already does.

### 3.6 Cold start and kids

- **Cold start:** with fewer than 5 positive-interest items there is
  no "Top Picks" row. The profile sees Trending, Recently Added and a
  quality-ranked "Popular in your library", and is offered REC4's
  onboarding genre picks. Each picked genre seeds affinity as if one
  title in it were completed. Nothing pretends to be personal before
  it is (REC4).
- **Kids and parental controls:** the rating filter is inside every
  candidate query (`parlour_rating_allows`), not UI hiding (REC4,
  D45).

### 3.7 Explanations

- Every personalised row names its seed or reason.
- Items carry up to two chips, for example "Sci-Fi · Denis
  Villeneuve", taken from the terms that scored highest for that
  item.

## 4. Data model (sketch, not a migration)

```sql
-- Metadata gaps (REC1's prerequisites). Fetched with the existing
-- details call: append_to_response gains keywords,recommendations,similar,
-- so there are no extra TMDB requests and none at page-render time.
ALTER TABLE media_items ADD COLUMN keywords   text[] NOT NULL DEFAULT '{}';
ALTER TABLE media_items ADD COLUMN vote_count integer;

CREATE TABLE tmdb_edges (               -- REC1
    item_id     uuid    NOT NULL REFERENCES media_items (id) ON DELETE CASCADE,
    kind        text    NOT NULL CHECK (kind IN ('recommendation', 'similar')),
    target_type text    NOT NULL CHECK (target_type IN ('movie', 'tv')),
    target_tmdb bigint  NOT NULL,
    rank        integer NOT NULL,
    fetched_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (item_id, kind, target_type, target_tmdb)
);
-- Joins to library items on (media_items.tmdb_id, kind). Edges to
-- titles not in the library feed Discover (REC5) later.

CREATE TABLE profile_feedback (         -- D50 (a)
    profile_id uuid NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    item_id    uuid NOT NULL REFERENCES media_items (id) ON DELETE CASCADE,
    signal     text NOT NULL CHECK (signal IN ('up', 'down', 'not_interested')),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (profile_id, item_id)
);

CREATE TABLE profile_affinity (         -- REC2, recomputed nightly and on stopped reports
    profile_id   uuid NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    feature_kind text NOT NULL CHECK (feature_kind IN ('genre', 'person', 'keyword')),
    feature_key  text NOT NULL,
    score        double precision NOT NULL,
    computed_at  timestamptz NOT NULL,
    PRIMARY KEY (profile_id, feature_kind, feature_key)
);

CREATE TABLE rec_impressions (          -- tuning (§7); local only, 90-day retention
    profile_id uuid NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    row_id     text NOT NULL,
    item_id    uuid NOT NULL REFERENCES media_items (id) ON DELETE CASCADE,
    shown_at   timestamptz NOT NULL,
    opened     boolean NOT NULL DEFAULT false,
    played     boolean NOT NULL DEFAULT false
);
```

Export coverage (`coverage.rs` makes every new column take a side).
The proposed defaults:

- `profile_feedback`: **Left out** (D99). Thumbs and dismissals stay
  on this server and do not follow a profile through bundle import.
- `profile_affinity` and `rec_impressions`: **Left out**. They're
  derived, or telemetry, and rebuilt after import.
- `keywords`, `vote_count` and `tmdb_edges`: provider metadata,
  handled like the other TMDB fields.

## 5. API (sketch)

- **`GET /api/v1/recommendations`** returns the active profile's
  rows. Each row has an id, a title, a seed (`{item_id, title}` or
  null) and items (`ItemDto` plus `reasons`). Rows obey grants and
  the rating cap.
- **`GET /api/v1/recommendations?seed={id}`** supplies related titles.
  Item details retain `similar` for older clients.
- **`GET /api/v1/feedback`** maps visible item IDs to the active profile's signals.
- **`PUT /api/v1/items/{id}/feedback`** takes
  `{"signal": "up" | "down" | "not_interested"}`. **`DELETE`** clears
  it.
- **Device-token (bearer) access** comes later, with the mobile video
  surface (REVIEW-2026-12-11 §7.1).

## 6. Compute

- **Affinity** is recomputed nightly, and for one profile after its
  stopped report. That's cheap: one profile's rows.
- **Scores** are computed per request, with a few minutes' cache per
  profile. At household scale that should be fast enough (not
  measured), and a row reflects the latest watch at once.
- **Materialised scores** (REC3's plan) are added only if a
  measurement shows a need.
- **TMDB edges** are refreshed weekly by a job (REC1), never at page
  render.

## 7. Checking that it works

- **Offline.** Dashboard → Recommendations → Run evaluation calls
  `POST /api/v1/admin/recommendations`. The request runs synchronously
  in a repeatable-read transaction with temporary affinity and score tables.
  For profiles with at least five eligible completed titles, hold out the
  most recent five (episodes count under their series). Ignore their signals
  in affinity and edge seeds, but keep their metadata in the candidate pool.
  Count recovered titles across profiles divided by all held-out titles.
  Compare quality weights 0, 0.5 and 1 without changing live scores. This
  tests the personalised ranker, not the cold-start fallback. With 20 or
  fewer candidates the test cannot distinguish good rankings from bad ones.
- **Online.** `GET /api/v1/admin/recommendations` reports 30-day totals
  by row type. Each returned tile counts as served even if offscreen. A
  poster click posts to `/api/v1/recommendations/{id}/open` with the
  impression ID. Playback credits the latest matching open on that profile
  within one hour. Repeated clicks and progress reports count once per tile.
  The nightly refresh removes expired impressions. Nothing leaves the server.
- **Tests (house style).**
  - The scoring and re-ranking functions are pure and
    fixture-tested.
  - These safety rules each get a test and a mutation check:
    1. A profile's rows never use another profile's data.
    2. The rating cap is applied in the candidate query.
    3. Not-interested and thumbs-down items never appear.
    4. Played items appear only in "Watch it again".
    5. Unavailable items never appear.

## 8. Build order (proposal; its place in line is D49)

| Step | Contents | TODO |
|---|---|---|
| R0 | Keywords, `vote_count` and TMDB edges through the existing details call; a backfill job | REC1 |
| R1 | Interest and affinity; pure functions and fixtures | REC2 |
| R2 | Scoring in SQL, re-ranking, the home rows API, the new "More like this" | REC3 |
| R3 | Web rows with explanations; feedback controls; cold start and onboarding | REC4, REC6 |
| R4 | Evaluation job, impressions and the admin view; weight tuning | REC7 |
| R5 | Discover with Request buttons (I2) | REC5 |

### Discover (REC5)

`GET /api/v1/discover/{kind}` uses the same unrestricted library access as
request search. For `movie` or `series`, it lists worldwide weekly trends,
popular titles and TMDB recommendations seeded by the leading global pick.
No viewing history goes to TMDB. Parlour removes available titles visible
through those grants and keeps each remaining title in its first row only.
Request opens a confirmation dialog. For shows, select seasons before
submitting. The normal Requests quotas and approval rules apply.

## 9. Later (would need a D10 change)

These ideas would need D10 changed, and none is proposed for v1.
D50 (c) parks them:

- learning from co-watching across profiles (collaborative signals);
- plot-text embeddings from a local model;
- reordering whole rows automatically by engagement.

## 10. Questions for the owner (answered 2026-12-12, D50)

- **Q-R1.** Add explicit feedback (thumbs up/down and "Not
  interested") to item pages and tiles? REC2 already scores a
  "dismissed" signal, but nothing in the UI produces one.
  **Answered:** yes, thumbs up/down plus "Not interested".
- **Q-R2.** Keep profiles strictly separate (REC2), with no
  household "popular with others" row? Such a row would show one
  profile's viewing to the others.
  **Answered:** strictly separate.
- **Q-R3.** Keep D10 as is for v1 (content-based, no ML), with §9's
  ideas parked?
  **Answered:** keep D10 for v1, with §9's ideas parked.
