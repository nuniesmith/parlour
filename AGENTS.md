# Working on Parlour — notes for agents

Parlour is a clean-room, MIT-licensed media server (Rust +
Postgres + embedded SvelteKit UI) replacing the owner's Emby.
**Never copy code, assets, or wording from Emby, Jellyfin,
or Silo** — behavioural parity and similar information
architecture are fine; their code and branding are not.

## Start here
- The shared agent context: `soul.md` and `memory.md` (§3a) in the [agents repo](https://github.com/nuniesmith/agents) — read alongside this file.
- `TODO.md` — the living checklist; work items top-down by
  phase, check boxes off in the same PR that does the work.
- `docs/DECISIONS.md` — settled judgment calls (D1 onward).
  Don't relitigate; if one must change, say so in the PR.
- `docs/ROADMAP.md`, `docs/ARCHITECTURE.md`,
  `docs/WEBUI-EMBY-NOTES.md` (UI spec for Phase 7),
  `docs/CUTOVER.md` (production deploy, pending).

## Where work happens
- Household testing uses https://parlour.7gram.xyz over Tailscale only. Princess proxies to Oryx, which reads the media from Sullivan over Samba. The separate demo was retired on 2026-12-21. Keep the server private and use disposable local data for automated tests.
- Never run `docker compose down` on the live project or edit its `.env`. A merge to main deploys to Oryx by itself (D118, D139), so the owner's merge is the approval; don't restart it any other way without asking. Never print, paste or commit secrets.
- Apple distribution is internal Household TestFlight only (D106). Get approval before uploading a build.

## Verify before you call anything done
- `cargo fmt --check`, `cargo clippy --workspace
  --all-targets -- -D warnings`, `cargo test --workspace`
  (unit). Web: `npm test`, `npm run check` (svelte-check 0/0) +
  `npm run build` in `web/`.
- Integration tests in `crates/server/tests/*_flow.rs` are
  `#[ignore]`d and need `PARLOUR_TEST_DATABASE_URL` pointing
  at a throwaway Postgres 17. **Each flow needs its own
  freshly created database** (they collide on seeded names
  otherwise). Remove throwaway containers when finished.
- A PR is **ready only when its own CI is green on its own
  head**. Known exception: GitGuardian sometimes flags the
  *fake fixture passwords* in test files — that is a false
  positive (verify with `gitleaks` and say so on the PR);
  triage lives in the owner's GitGuardian dashboard.

## Traps already paid for once
- sqlx: **literal SQL strings only** — `query_as` rejects
  dynamically built SQL. Follow the existing query style.
- After adding a migration file, `touch crates/db/src/lib.rs`
  or local incremental builds may not pick it up
  (CI is unaffected).
- docker compose: if you override `POSTGRES_PASSWORD`, set
  `PARLOUR_DATABASE_URL` to the *same* password in the same
  env, or the app can't log into its own database.
- First-admin bootstrap (`PARLOUR_ADMIN_USER` /
  `PARLOUR_ADMIN_PASSWORD`) only fires when **zero** users
  exist. Changing the env later does nothing to real users.
- Session cookie is `Secure` on the test instance — test
  logins over the https name, not the raw port.
- Ports are Parlour's own: **8585** HTTP, 8586 reserved.
  Not Emby's 8096.
- Media mounts are read-only by default; anything that
  writes next to media (sidecars, Phase 8) needs the
  per-library opt-in designed there — don't just flip the
  mount. XFER5 built it: `write_sidecars` per library plus a
  writable bind mount for just that library's folder
  (`docs/IMPORT-EXPORT.md` §13.11).
- The image's FFmpeg is Debian 13's 7.1 (D66); flows run with
  the host's, which may be older. 7.1's command line ignores
  `-color_trc` / `-color_primaries` given as output options:
  mark colour on the frames (`setparams`). To check a flow
  against the image's FFmpeg, see `docs/FLOW-TESTS.md` §3.
- Start FFmpeg the way T1's runner does
  (`crates/transcode/src/ffmpeg.rs::run`): stdin closed,
  `kill_on_drop`, and a time limit or a watchdog. Two spawns
  without the first two were found in review 2026-12-13 (R2).
  In `catalog`, `probe::run_tool` does all three for ffprobe and
  the cover extraction (T29).
- A child process a test starts must end by itself, or be killed
  when dropped. Otherwise a failing test leaves it running, holding
  the test run's output open, and the run hangs instead of failing
  (review 2026-12-13).

## House rules
- Branch + PR for everything; the owner merges. Author
  commits as yourself if you're an agent session, and say
  plainly in the PR body what was verified and how.
- Every merged feature updates `TODO.md` checkboxes and
  `docs/` in the same PR. A new judgment call gets a
  DECISIONS entry (next D number).
- Secrets never appear in commits, PRs, logs, or chat —
  presence and length only.
