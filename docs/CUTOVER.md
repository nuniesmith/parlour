# Emby → Parlour cutover checklist (E4)

Phase 1's finish line is operational, not code: **a week of real
household use with Emby off** — movies + TV, both users,
subtitles on, resume working, zero "we had to go back to Emby
for X" moments. This checklist is the run.

## Before the week

1. **Verify the existing deployment on Oryx** (D139). Connect over
   Tailscale to https://parlour.7gram.xyz through Princess. Keep it private;
   the separate demo is retired. Confirm the configuration without
   displaying secret values
   (database password, admin bootstrap, `TMDB_API_KEY`,
   `PARLOUR_TMDB_API_KEY` if set separately,
   `PARLOUR_EMBY_URL` + `PARLOUR_EMBY_API_KEY` for the import,
   `PARLOUR_STREAM_SECRET` so stream tokens survive restarts, and
   `PARLOUR_TRUSTED_PROXIES` set to Princess's address as Parlour sees
   it, T19). Without that list every remote client looks like
   Princess: one client's bad sign-ins lock everyone out, sign-in logs
   show Princess, and everyone counts as on the LAN. To check it,
   play something from outside, then find its card under Server →
   Sessions ("Now playing"). It should show your own address, not
   Princess's, with no "as reported by proxy" note.
   Tailscale can hide an address behind Docker's own, such as
   172.18.0.1 ([why](https://github.com/tailscale/tailscale/issues/10205)).
   If the note names one, run `sudo tailscale set
   --snat-subnet-routes=false` on Oryx. If the card shows one without a
   note, it happened on Princess: restart Docker there. Never use that
   setting on Princess. It is an exit node, and devices going out through
   it would lose the internet.
   Stopping or recreating the container is clean (T18): Parlour
   stops within about 5 s of `docker stop`. A job that a restart cut
   short shows as failed, "interrupted by a server restart". The
   nightly scan runs a cut-short scan again; start anything else
   again by hand.
2. **Libraries**: create the real movie/show libraries in Admin,
   point them at the media paths, grant each profile access,
   scan, then run metadata matching; clear the review queue.
3. **Accounts**: invite Kayla (Admin → Users & invites), create
   her profile, set PINs if wanted.
4. **Import watch state** (Server → Library → Emby import). It needs an
   API key made in Emby (Advanced → Api Keys):
   - Dry run for Jordan's Emby user → Jordan's profile. Read the
     report: unmatched and ambiguous lists are the fix-list
     (usually missing TMDB ids in Parlour — match those items by
     hand in the review queue, then re-run the dry run).
   - Import for real. Repeat for Kayla's Emby user → her profile.
   - Spot-check: Parlour's Continue Watching should look like
     Emby's did. Emby has a show's next episode in that row too; here
     it is in Next up. A title someone had removed from the row in Emby
     is back: marking it watched or unwatched takes it off.
   - Import again whenever someone has gone back to Emby. It adds to
     what the profile has here and takes nothing away (D184).
5. **Clients**: put the apps on the phones and the TV
   ([how](../clients/README.md)), and open https://parlour.7gram.xyz
   in the browsers; keep Emby installed but unused.

## The week

- Use Parlour for everything. Log every "had to go back to
  Emby" moment and every pain (however small) as an issue.
- Subtitles on, resume across devices (start on TV, finish on
  laptop) at least once each.

## After the week

- Fix the top pains (new milestone or Phase 2 pull-forwards).
- Port swap (D1): the public route moves to Parlour as the
  household default; Emby's port closes.
- Emby stays installed, data untouched, for one more month as
  the rollback — then it's retired.

## Going public (T9, D86)

Before any port faces the internet (the port swap above, or anything
else):

- **HTTPS only.** The proxy terminates TLS; Parlour's own port stays
  bound to the LAN and tailnet. Set `PARLOUR_COOKIE_SECURE=true` and
  `PARLOUR_TRUSTED_PROXIES` (step 1).
- **Check the headers from outside:** `curl -sI https://<public
  name>/` shows `strict-transport-security: max-age=31536000`,
  `content-security-policy` (ending in `frame-ancestors 'none'`),
  `x-content-type-options: nosniff` and `referrer-policy:
  same-origin`. If HSTS is missing, Parlour thinks the client is on
  the LAN, so the trusted-proxy list is wrong. Princess adds an HSTS
  header of its own, ending in `includeSubDomains`, which says nothing
  about the list. Behind it, check the address as in step 1.
- **Sign-ins and PINs lock** after four wrong tries, per account,
  per profile and per address, from a minute up to an hour. A restart
  clears the locks.
- **Every route but sign-in, invites, `/healthz` and the version
  refuses without a session.** `router_walk_flow` checks this, and
  checks that non-admins get 404 on every admin route.
- **Podcast fetches can't reach the LAN.** A feed, enclosure,
  chapters file or image on a private address fails with "could not
  connect". So do a title's pictures and a station from the radio
  directory (D181). Live TV sources, and a station given by its
  address, still may.

## Rollback

At any point before the port swap: stop using Parlour, keep
using Emby. Nothing in this process writes to Emby (the client
is read-only), and Parlour's imported state is a copy.
