# Parlour

**A self-hosted media server in Rust for your movies, shows, music,
audiobooks, podcasts, live TV and radio.**

One server holds the library, the accounts and the transcoding. You watch
and listen in the browser, or in the iOS, Android and Fire TV apps.

![Home in the Parlour web UI: libraries for audiobooks, movies, music and shows, and films to continue](docs/images/home.webp)

*Invented titles, for the screenshot.*

> Parlour provides no content. You point it at media you own, on your own
> server.

## Status: running, and looking for testers

Parlour runs every day on its owner's home server. Few people have used it
anywhere else, so **your setup is the test it needs most**. Expect rough
edges, keep your current server until you trust this one, and back up the
database before you update.

| Part | State |
|---|---|
| Server and web UI | In daily use on one household's server |
| Software (CPU) transcoding | Works |
| NVIDIA transcoding | Built. Its H.264 settings passed a short test on one GeForce card |
| Intel and AMD transcoding | Built, **never run on a real GPU** |
| iOS app | In use through a private TestFlight, with no public build yet |
| Android and Fire TV apps | Built and tested without a device; you build the APK yourself |

The steps below run the newest
[release](https://github.com/nuniesmith/parlour/releases). Below 1.0, anything
may still change between two releases. Images are for 64-bit Intel and AMD
machines (`linux/amd64`) only.

## What it does

- **Movies and shows.** Scans your folders, matches titles with TMDB and
  optionally TheTVDB, and reads NFO files. Keeps each profile's place, and
  skips intros and credits. Shows a film's sequels, trailers and extras, and
  what else its cast is in.
- **Music.** Albums, artists and songs from your files' own tags, at an even
  volume and with lyrics from your files. The apps play an album without gaps.
- **Playback that explains itself.** Plays the original file when the device
  can. When it can't, Parlour converts the stream and tells you why. Quality
  adapts to the connection, with no bitrate menu.
- **Subtitles.** Embedded and separate files, forced tracks, and picture
  subtitles drawn into the video when a device can't show them.
- **Audiobooks and podcasts.** Chapters, bookmarks, speed, a sleep timer,
  series and authors. Your place follows you between devices.
  Read a podcast's transcript as it plays, and search what was said. Phones can
  send sats to a show from your own Lightning wallet.
- **Live TV and radio.** M3U playlists, XMLTV guides, HDHomeRun tuners and
  internet radio. Watch-live only: there is no recording.
- **Playlists** of songs, books, podcast episodes, or films and episodes.
- **Your phone and your TV.** A phone keeps films, episodes, books, podcasts and
  albums for when you are offline. A phone or a browser can also choose what a
  Fire TV plays, and be its remote.
- **Requests.** People ask for a title in Parlour, and it goes to Radarr or
  Sonarr. Book requests use Prowlarr and qBittorrent. A Discord bot can take
  requests too, if you [build the image with it](docs/REQUESTS.md#discord).
- **Recommendations** from each profile's own history and ratings, worked out
  on your server.
- **A household's accounts.** Invite-only sign-up, profiles with PINs, and
  library access and rating limits for each profile.
- **Moving in and out.** Imports watch history from Emby, exports the whole
  server to one file, and makes nightly backups.
- **No telemetry, no vendor account, no paywall.** The server calls outside
  services such as TMDB, podcast feeds and guide sources only for the features
  that use them.

Not here: ebook libraries, DVR, plugins, and clustering.
[What works where](docs/PLATFORMS.md) compares the web, phone and TV apps.

## Try it

You need Docker with Compose, on a 64-bit Intel or AMD machine.

1. Get the files:

   ```sh
   git clone https://github.com/nuniesmith/parlour.git
   cd parlour
   cp .env.example .env
   ```

2. Edit `.env`:
   - Replace `change-me` with one new password in **both**
     `POSTGRES_PASSWORD` and `PARLOUR_DATABASE_URL`. They must match. Use
     letters and digits, because the second one is a URL.
   - Set `PARLOUR_MEDIA_PATH` to your media folder on this machine. The
     container sees it as `/media`, read-only.
   - Uncomment `PARLOUR_ADMIN_USER` and `PARLOUR_ADMIN_PASSWORD` and set both.
     They create the first account and are ignored after that.
   - For posters and descriptions, uncomment `TMDB_API_KEY` and set a
     [free TMDB key](https://www.themoviedb.org/settings/api).

3. Start it with `docker compose up -d`, then open `http://<server>:8585` and
   sign in.

4. Under **Server → Library**, add a library. Give its folder as the container
   sees it, such as `/media/movies`, then press **Scan**.

5. Under **Server → Users → Library access**, grant the library to your
   profile. **Until you do, Home shows no libraries**, even to an admin.

**To update,** read the
[release notes](https://github.com/nuniesmith/parlour/releases), back up the
database, then get the new image:

```sh
docker compose exec -T db sh -c 'pg_dump -U "$POSTGRES_USER" "$POSTGRES_DB"' > parlour.sql
docker compose pull && docker compose up -d
```

**To choose a version,** set `PARLOUR_VERSION` in `.env` to a release's number,
such as `0.1.0`. With `main` you get every change as it is merged, which is newer
and less tried.

**To go back,** set `PARLOUR_VERSION` to the release you had, and restore the backup
you made then. An older image can't open a database that a newer one upgraded. This
replaces the whole database, so what you watched since the backup is forgotten:

```sh
docker compose stop parlour
docker compose exec -T db sh -c 'dropdb -U "$POSTGRES_USER" "$POSTGRES_DB" && createdb -U "$POSTGRES_USER" "$POSTGRES_DB" && psql -q -U "$POSTGRES_USER" "$POSTGRES_DB"' < parlour.sql
docker compose up -d
```

**To use a GPU,** uncomment the `COMPOSE_FILE` line for your vendor in `.env`.
Each of those files says what the host needs. Server → Streaming shows whether
the test encode passed.

**To reach it away from home,** use a private network such as Tailscale, or
put an HTTPS reverse proxy in front. Behind a proxy, set
`PARLOUR_COOKIE_SECURE=true` and list the proxy in `PARLOUR_TRUSTED_PROXIES`.
Parlour hasn't had an outside security review, so prefer the private network.

## The apps

The phone and TV apps connect over HTTPS only, so your server needs an HTTPS
address before they can sign in.

- **Android and Fire TV:** build an APK and install it yourself. The steps are
  in the [client guide](clients/README.md#android-phone-n1n3). Android 8 or
  later.
- **iOS and iPadOS:** the only build is the owner's private TestFlight. With a
  Mac you can [run it in the simulator](clients/README.md#ios-s1).

## Help out

**Test it.** The most useful reports right now are:

- **GPU transcoding.** Nobody has tried an Intel or AMD card, and we have yet to
  hear of a whole film converted on an NVIDIA one.
- **Android phones and Fire TV**, following the checks in the
  [client guide](clients/README.md).
- **Libraries that aren't like ours:** how your files are named, and what
  Parlour got wrong.
- **Your first hour.** If the steps above didn't work, that's a bug.

[Open an issue](https://github.com/nuniesmith/parlour/issues/new/choose) for a
bug, a test result or a feature request. For a feature, say what you were
trying to do; that helps more than a design.

**Contribute.** [CONTRIBUTING.md](CONTRIBUTING.md) covers the setup, the checks
and the clean-room rule. For anything bigger than a small fix, open an issue
first, because many designs are already settled.

## Next

- GPU transcoding proven on real cards.
- Android and Fire TV checked on real devices.
- What testers run into.

The [roadmap](docs/ROADMAP.md) has the order, and [TODO.md](TODO.md) every task.

## How it's built

| Part | Choice |
|---|---|
| Server | Rust with Axum, one binary |
| Database | PostgreSQL 17, which also runs the job queue |
| Web UI | SvelteKit 2 and Svelte 5, embedded in the server |
| Transcoding | FFmpeg, run as a separate process |
| Apps | Kotlin Multiplatform and Compose, with Media3 on Android and AVPlayer on iOS |

Parlour is an original implementation. Emby, Jellyfin and Silo inspired how it
behaves; none of their code, artwork or wording is in it.

- [Architecture](docs/ARCHITECTURE.md): the code layout and how each part works
- [Decisions](docs/DECISIONS.md): what was settled, and why
- [Live TV and radio](docs/LIVE-TV.md), [Music](docs/MUSIC.md), [Requests](docs/REQUESTS.md),
  [Import, export and backups](docs/IMPORT-EXPORT.md)

## Licence

MIT. See [LICENSE](LICENSE).
