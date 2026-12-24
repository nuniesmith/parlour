# What works where

Reviewed 2026-12-24 by comparing the code of the server, the web UI and the
three apps. **"Yes" means built, and tested on simulators, in a browser or in
unit tests.** Android and Fire TV have not run on a real device yet
([steps](../clients/README.md)).

| Feature | Web | iPhone, iPad | Android phone | Fire TV |
|---|---|---|---|---|
| Films and shows: browse, filter, search, details | Yes | Yes | Yes | Yes |
| Player: resume, audio, captions, skip intro, next episode, "Still watching?" | Yes | Yes | Yes | Yes |
| Thumbnails while scrubbing | Yes | No (G2) | No (G2) | No (G2) |
| Picture-in-picture | Yes | Yes | Yes | No, by design (D128) |
| Audiobooks: shelves, chapters, bookmarks, series, authors | Yes | Yes | Yes | Yes |
| Podcasts: episodes, chapters, transcripts, support links | Yes | Yes | Yes | Yes |
| Speed, sleep timer, media keys or lock screen | Yes (G1) | Yes | Yes | Yes |
| Playlists | Yes | Yes | Yes | Yes |
| Collections | Yes | Read only | Read only | Read only |
| Live TV with the XMLTV guide | Yes | Yes | Yes | Yes |
| Internet radio, favourites, now playing | Yes | Yes | Yes | Yes |
| Music | No (G4) | No (G4) | No (G4) | No (G4) |
| Marks, ratings, recommendations, preferences | Yes | Yes | Yes | Yes |
| Recent searches | Yes | No (G3) | No (G3) | No (G3) |
| Discover and requests | Yes | Yes | Yes | Yes |
| Downloads | No, by design | Yes | Yes | No, by design (D136) |
| Server admin | Yes | Yes, the web pages | Yes, the web pages | No, by design (D120) |
| Suggestions on the TV's own home screen | — | — | — | No (G5) |

Live TV can be watched, not recorded, everywhere. The player has no quality
menu anywhere (D46). [UI-API.md](UI-API.md) maps each action to its route.

## Gaps, in order

- **G1. The web had no speed, sleep timer or media keys**, though the README
  promised the first two. Fixed with this review.
- **G4. Music isn't there at all.** A music library can be added, but its scan
  reads nothing. This is the largest gap: catalogue, API and four screens.
- **G2. The apps don't show thumbnails while scrubbing.** The server already
  makes them and names them in playback-info, so only the apps change.
- **G3. The apps don't offer recent searches.** The server keeps them per
  profile, but its routes don't accept a device token yet.
- **G5. Fire TV shows nothing on its home screen**, such as the next episode.
  This needs a real Fire TV to check.
