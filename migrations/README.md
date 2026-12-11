# Migrations

Timestamped SQL files, append-only, never renumber or edit one that
has run. Applied by the server at startup via `sqlx::migrate!()`.

Naming: `YYYYMMDDHHMMSS_description.sql`

A new file's version must sort after the newest file already here,
even when that one is dated in the future. sqlx applies every
unapplied migration in version order and doesn't refuse an older
version, so a file dated earlier than the newest would run before it
on a fresh database but after it on one that already has it. As of
2026-12-11 the newest is `20261214000000_reviewfix_max_rating.sql`, so
the next one is `20261215000000_…` or later, not today's timestamp.
