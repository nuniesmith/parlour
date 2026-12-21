# Test server (S2, N5)

A disposable Parlour for testing the phone apps with a known account and
title, without touching a household library. It is tailnet-only, like every
7gram name: the iPhone app ships through internal TestFlight (D106), so no
Apple reviewer needs it. Publishing to a store would need a public review
server first, which D106 leaves to a later decision.

On sullivan it is the opt-in `parlour-demo` Compose profile, proxied by
princess at `https://parlour-demo.7gram.xyz`. Its secrets live in sullivan's
`.env` as `PARLOUR_DEMO_*`; the reviewer is `review` with a PIN-free Review
profile.

Use a separate HTTPS deployment with a fresh database, storage, secrets and
hostname. Do not expose a household server, reuse its database or attach real
libraries. Disable external metadata, requests and integrations. Use a separate
administrator for setup. Give a non-admin reviewer only a PIN-free Review profile
and read access to Movies.

Run in an empty demo media directory with FFmpeg. This produces a synthetic
test pattern, quiet tone and caption without a third-party film or soundtrack.
For additional titles, document public-domain status in the distribution regions.

```sh
title='Parlour Test Pattern (2026)'
mkdir "$title" && ffmpeg -nostdin -v error -f lavfi -i testsrc2=size=640x360:rate=24 \
  -f lavfi -i sine=frequency=330 -t 300 -c:v libx264 -preset ultrafast \
  -pix_fmt yuv420p -g 48 -c:a aac -af volume=0.1 -movflags +faststart "$title/$title.mp4" &&
printf '1\n00:00:01,000 --> 00:00:12,000\nWelcome to Parlour.\n' > "$title/$title.en.srt"
```

## Deploy

On a host that runs no household Parlour, copy the repository's compose file
and give it its own project and env file, so the database, artwork and cache
volumes are new. `demo.env` holds only:

- `POSTGRES_PASSWORD`, plus `PARLOUR_DATABASE_URL` with that same password;
- `PARLOUR_STREAM_SECRET` and the first-admin `PARLOUR_ADMIN_USER` /
  `PARLOUR_ADMIN_PASSWORD`, all new random values;
- `PARLOUR_MEDIA_PATH` set to the demo media directory;
- `PARLOUR_COOKIE_SECURE=true` and `PARLOUR_URL_PUBLIC` set to the demo's
  HTTPS name (on the tailnet, despite the variable's name), with no LAN or
  tailnet address.

Leave out every metadata, Emby, integration, webhook and backup key.

```sh
docker compose -p parlour-demo --env-file demo.env up -d
```

Put it behind an HTTPS reverse proxy on its own hostname, reachable only
from the tailnet. Then provision it,
passing credentials as environment variables, never as arguments:

```sh
DEMO_URL=https://demo.example.org DEMO_ADMIN_USER=… DEMO_ADMIN_PASSWORD=… \
DEMO_REVIEW_USER=… DEMO_REVIEW_PASSWORD=… scripts/store-demo.sh
```

The script refuses a server that already has a library. It creates Movies on
`/media/`, scans it, adds the reviewer by invite, names their only profile
Review without a PIN, grants Movies alone and checks that admin routes answer
404 to the reviewer. It prints the titles and the advertised addresses.

## Before each test round

From an iPhone on the tailnet, sign in, choose Review, play with English
captions, seek, stop after two minutes and check resume. Confirm the printed
addresses belong only to the demo. Reset progress between rounds and revoke
test devices in Settings → Devices. Never paste the credentials into chat,
issues or pull requests.
