# What works where

Reviewed 2026-12-24 by comparing the code of the server, the web UI and the
three apps. **"Yes" means built, and tested on simulators, in a browser or in
unit tests.** Android and Fire TV have not run on a real device yet
([steps](../clients/README.md)).

| Feature | Web | iPhone, iPad | Android phone | Fire TV |
|---|---|---|---|---|
| Films and shows: browse, filter, search, details | Yes | Yes | Yes | Yes |
| Cast with pictures, and what else someone is in (D186) | Yes | Yes | Yes | Yes |
| A film's sequels as a collection, from TMDB (D187) | Yes | Yes | Yes | Yes |
| Trailers and extras from the title's own folder (D188) | Yes | Yes | Yes | Yes |
| Watched ticks, episodes left, jump to a letter (D163) | Yes | Yes | Yes | Yes, letter as a filter |
| Marking a whole show or season, a favourites filter (D165) | Yes | Yes | Yes | Yes |
| On now on Home (D164) | Yes | Yes | Yes | Yes |
| Home's rows in the profile's own order (D167) | Yes | Yes | Yes | Yes, after its buttons and libraries |
| Hiding or finishing a book from Continue listening (D168) | Yes | Yes | Yes | On the book's page |
| Play the next unwatched episode from a show's page | Yes | Yes | Yes | Yes |
| Choosing a film's edition (D158) | Yes | Yes | Yes | Yes |
| Films in several parts, one after the other (D159) | Yes | Yes | Yes | Yes |
| Player: resume, audio, captions, skip intro, next episode, "Still watching?" | Yes | Yes | Yes | Yes |
| Thumbnails while scrubbing | Yes | The video itself moves (D148) | Yes | Yes |
| Picture-in-picture | Yes | Yes | Yes | No, by design (D128) |
| Playing on a TV, with this device as its remote (D190) | Yes | Yes | Yes | It is the TV |
| Audiobooks: shelves, chapters, bookmarks, series, authors | Yes | Yes | Yes | Yes |
| Podcasts: episodes, chapters, transcripts, people, support links | Yes | Yes | Yes | Yes |
| Paying a podcast from your own wallet, once or while listening (D155, D156) | No, by design (D53) | Yes, untried with a real wallet | Yes, untried with a real wallet | No, by design |
| Speed, sleep timer, media keys or lock screen | Yes (G1) | Yes | Yes | Yes |
| Playlists, also of films and episodes, played one after the other (D189) | Yes | Yes | Yes | Yes |
| Collections of audiobooks | Yes | Yes; changed on the web pages | Yes; changed on the web pages | Read only (D120) |
| Live TV with the XMLTV guide | Yes | Yes | Yes | Yes |
| 4K HDR and other 10-bit films as they are (D170) | When the browser decodes them | When the iPhone decodes them; converted on a mobile network (D176) | When the phone decodes them | When the TV decodes them |
| Converted films in HEVC, when the server's card makes it (D191) | When the browser's chip plays it | Yes | When the phone's chip plays it | When the TV's chip plays it |
| Channels the player can't decode, such as MPEG-2 from an antenna | Converted (D151) | Converted | Converted when the phone can't | Converted when the TV can't |
| Internet radio, favourites, now playing | Yes | Yes | Yes | Yes |
| Music | Yes | Yes | Yes | Yes |
| Songs equally loud (D152) | Yes | Yes | Yes | Yes |
| Lyrics from your own files (D153) | Yes | Yes | Yes | Yes |
| No gap between songs | No (D150) | Yes | Yes | Yes |
| Marks, ratings, recommendations, preferences | Yes | Yes | Yes | Yes |
| Recent searches | Yes | Yes | Yes | Yes |
| Discover and requests | Yes | Yes | Yes | Yes |
| Downloads: films, episodes, books, podcasts, albums | No, by design | Yes | Yes | No, by design (D136) |
| Tabs, and one Settings page (D162) | Sidebar | Yes | Yes | No, buttons on Home |
| Server admin | Yes | Yes, the web pages | Yes, the web pages | No, by design (D120) |
| Suggestions on the TV's own home screen | — | — | — | Not possible (G5) |

Live TV can be watched, not recorded, everywhere. The player has no quality
menu anywhere (D46). [UI-API.md](UI-API.md) maps each action to its route.

## Gaps, in order

- **G1. The web had no speed, sleep timer or media keys**, though the README
  promised the first two. Fixed with this review.
- **G4. The apps didn't play music.** Fixed on 2026-12-24 ([how](MUSIC.md)).
  Songs go into playlists on the web and in every app.
- **G2. The apps didn't show thumbnails while scrubbing.** Fixed on Android and
  Fire TV on 2026-12-24. An iPhone already moves the video itself (D148).
- **G3. The apps didn't offer recent searches.** Fixed on 2026-12-24. A
  profile's list is the same on the web and in every app.
- **G6. MPEG-2, HEVC and Dolby channels were refused** on the web and mostly
  on an iPhone. Fixed on 2026-12-24: the server converts them (D151).
- **G7. Radio stations that send Vorbis or FLAC didn't play** anywhere, nor
  Opus ones on the web. Fixed on 2026-12-24 in the same way.
- **G8. Changing a collection from a phone** meant finding it in Server admin.
  Since 2026-12-24 admins have buttons that open the right page.
- **G5. Fire TV shows nothing on its home screen**, such as the next episode,
  and can't. Amazon [ended the row for apps' own
  suggestions](https://developer.amazon.com/docs/fire-tv/recommendations-send-recommendations.html)
  in May 2025. Its [replacement](https://developer.amazon.com/docs/fire-tv/get-started-with-firetv-integration-sdk)
  takes only apps Amazon has allowed, with their titles in a catalog filed with
  Amazon, which a private library can't be.
