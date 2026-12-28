# Films and episodes offline: design (2026-12-24)

**Accepted by the owner on 2026-12-24 (D141). Steps 1 to 3 and 6 of the build
order are built, so phones can keep what needs no conversion.** Counts and code were read at `a26a0a2`.
It covers TODO's S4 (iOS) and N6 (Android). Fire TV has no downloads
(D136).

**Recommendation:** a download is one MP4 file, fetched the way audiobooks
are (D135, D136). The server hands over the original when the phone can play
it and it isn't too big. Otherwise it makes a copy first. The Downloads page,
the PIN, the checksum and resuming after a restart already exist and stay as
they are.

## What the real library needs (counted 2026-12-24)

| An iPhone would get | Films | Episodes |
|---|---|---|
| The original | 7 | 212 |
| A quick copy | 24 | 2,648 |
| A conversion, because the file is over 5 Mb/s | 136 | 4,092 |
| A conversion, because of the picture | 10 | 264 |
| Unknown | 0 | 1 |

**82% of films and 60% of episodes need a full conversion**, nearly all for
their size. At their average rate, those large films would take 15 GB for
two hours and those episodes 3.5 GB for 44 minutes. So the build starts
with the 2,860 episodes and 31 films that need none, and conversion speed is
measured before the rest is promised.

## Questions for the owner (answered: all as recommended)

1. **How big may a download be?** Recommended: about 4.5 GB for a two-hour
   film at most, which is 720p when Parlour has to convert it. You ruled out
   quality menus (D46), so this is one fixed rule for everyone.

   | Rule | Two-hour film, at most | 44-minute episode, at most |
   |---|---|---|
   | 540p | 1.9 GB | 0.7 GB |
   | **720p** | **4.5 GB** | **1.7 GB** |
   | 1080p | 7.3 GB | 2.7 GB |

   These are caps; easy pictures come out smaller.
2. **May films use mobile data?** Recommended: Wi-Fi only, with "Download now
   anyway" on the title. Audiobooks keep using any connection (D135).
3. **One title at a time, or whole seasons?** Recommended: films and single
   episodes first, plus "Download next 3 episodes" on a show. A 20-episode
   season could take over 30 GB and hours of converting.
4. **Which phone first?** Recommended: iPhone, because it is the one being
   tested.

## Why one file and not Apple's HLS downloads

S4 planned `AVAssetDownloadTask`, which saves a stream. I recommend against
it:

- It exists only on Apple devices, so Android would need a second design.
- It has no whole-file checksum, and iOS decides where the package lives, so
  `Keep.kt` couldn't manage it with the audiobooks.
- It downloads a finished playlist, so the server converts first either way.

One MP4 plays from disk in both apps' players and reuses the shared code.

## What the server does

**A manifest**, `POST /api/v1/items/{id}/download`, in the shape of the
audiobook one (`API-AUDIO.md` §7.2): size, SHA-256, address, version, and
`converting` while the file is being made. It lists one file, picked in this
order:

| The title's file | The phone gets | Cost to the server |
|---|---|---|
| The phone opens it, at most 5 Mb/s | The original | None |
| Only the container or sound doesn't suit, at most 5 Mb/s | A copy with the same picture; sound as AAC where needed | Little: about as fast as the disk |
| The phone can't play the picture, or it is over 5 Mb/s | A 720p H.264 copy with stereo AAC | A full conversion |
| HDR the server can't map, or no working encoder | Nothing, with the reason | None |

A one-minute 1080p test file on an 8-core orb took 1.5 s to copy and 4.5 s
to convert to 720p. On Oryx, real films convert to 720p at these speeds
(measured 2026-12-24, two minutes of one file of each kind; 1x is playing
speed):

| File | Like it | Card | Processor |
|---|---|---|---|
| Show, H.264 1080p | 2,954 | 23.7x | 11.0x |
| Show, HEVC 1080p | 661 | 25.8x | 8.8x |
| Show, HEVC 1600p | 197 | 16.2x | 4.1x |
| Film, H.264 800p | 111 | 18.5x | 7.6x |
| Show, MPEG-4 360p | 82 | 23.3x | 11.0x |
| Film, HEVC 804p | 13 | 17.7x | 6.6x |

So a 43-minute episode takes about 2 minutes and a 146-minute film about 8.
HDR files weren't measured. Their colours are mapped too, so they take longer.

- **The iPhone says whether it plays HEVC.** For downloads the app asks iOS and
  reports the answer. Streaming keeps its own report, which is H.264 only
  (`Phone.kt`, `plan`).
- **Watching comes first.** One download conversion runs at a time. It waits
  while a viewer needs the encoder, and stops for one who arrives.
- **The copy waits for the phone.** Today's cache may delete a copy 15
  minutes after its last use. A copy made for a download stays for 24 hours
  or until the phone has it. It counts toward the cache's size (D58), and the
  free-space floor still wins (D62).
- **Longer addresses.** Stream addresses end after 6 hours. A 4.5 GB file
  needs a steady 1.7 Mb/s to finish in that time, and a new address starts
  the file again. Download addresses last 24 hours. They still stop when the
  device or the profile's access is removed.

## What the phone keeps

The file, the title's page and poster, its text subtitles in every language,
the skip times and which episode comes next.

- **Sound:** the one track chosen on the title's page, or the profile's
  language.
- **Text subtitles** inside the file are taken out before the download starts.
  The server reads the whole file for that, and the manifest says `converting`
  until it has (D175).
- **Picture subtitles** (PGS, VobSub) aren't kept in the first version.
  Drawing them in means a full conversion per language. The page says so.
- **Not kept:** scrub thumbnails.
- **The next episode** plays by itself only when it is downloaded too.
- **Space:** the app checks the free space before it starts. Android copies
  each file after checking it, so a 4.5 GB film would need 9 GB for a moment.
  A file over 200 MB stays where Android saved it. On Android 10 and older,
  other apps with file access can see it there.
- **Finished films stay** until someone removes them, as audiobooks do.

## Where you got to

Positions watched offline go to the server later, and the newer one wins, as
for audiobooks. `POST /api/v1/sync/progress` takes films since D142. Two
things needed care:

- **The time to compare.** `user_data.updated_at` also changes with a
  favourite, so it would wrongly beat an offline position. A new
  column, `position_at`, holds when the position last changed, by watching or
  by marking. Exports leave it out; an import sets it from `updated_at`.
- **Watched stays watched**, as it does online. An offline viewing adds
  no play count and no Activity line in the first version.

## Build order

1. *Built.* **Server:** the manifest, originals and quick copies, and the longer
   addresses. A title that needs a conversion says it can't be downloaded
   yet. A flow test covers each row of the table above.
2. *Built (D142).* **Server:** offline positions for films and episodes.
3. *Built (D143).* **iPhone:** Download on films and episodes, and playing from Downloads.
4. *Done on Oryx, above.* **Measure** a few real films' conversion on the server that will run
   Parlour, on its card and on its CPU.
5. *Built (D146).* **Server:** conversions, one at a time, giving way to viewers. If they
   take too long to wait for, the app says so and picks the file up later.
6. *Built (D144).* **Android:** the same as step 3.
7. *Built (D145).* "Download next 3 episodes" on a show, on both phones.

## Not checked yet

- Conversion speed of HDR films, and a conversion made by Parlour itself on
  Oryx's card.
- Whether iOS and Android finish a file of several gigabytes in the
  background, with the phone locked. The largest download tested was a
  635 MB audiobook, in the iPhone simulator.
- Playing a copied HEVC file on a real phone.
