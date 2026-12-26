# Music

How Parlour catalogues and plays music (D147). The code is
`crates/catalog/src/music.rs` (the scan) and `crates/server/src/music.rs`
(the API, whose routes and parameters are listed at its top).

## What a scan makes of your files

Parlour reads the tags. The names of files and folders fill in what the tags
leave out.

- **An album** is its album artist, title and year. The year is the one most of
  its songs have.
- **A song** is its album, disc, track number and title. The same song as FLAC
  and as MP3 is one song with two files.
- **Without an album artist tag**, the files of one folder that name the same
  album belong together. The album is by the artist all of them start with, or
  by "Various Artists". Two album artists in one folder make two albums, also
  when both are called "Greatest Hits".
- **Disc folders** such as `CD 1` and `CD 2` belong to the album above them.
- **Several artists** are split only at `;` and at "feat.", "ft." or
  "featuring". "AC/DC" and "Earth, Wind & Fire" stay one artist each.
- **Covers** come from a picture in the folder, or else from inside a song.

Because songs are known by their tags, renaming or moving files keeps likes,
play counts and playlists. So does changing the tags of a file where it is.
Changing the tags and moving the file between two scans makes it a new song.

When one file in a folder is new or changed, the scan reads that whole folder
again, because an album is worked out from all its files together. Folders
without changes are not read.

## Playing

The app says which player it is (`client`), and may add the formats it tested
itself (`plays=flac,opus,vorbis`). Of a song's files it gets the largest one it
can play as it is. If it can play none of them, the server makes an AAC copy at
256 kb/s in stereo, and answers 503 with `Retry-After` until that is ready.

A song's address works for 6 hours. A queue that lasts longer asks for its songs
again with `GET /music/tracks?ids=`.

A song counts as played once, when it stops after half its length or after
4 minutes. Music keeps no position, doesn't show in Continue Watching, and
doesn't write a line in Activity for each song. An admin sees what is playing in
Now Playing.

## Even volume

Songs from different albums play equally loud (D152). The server measures each
song's loudness in the background after a scan, and players turn loud songs down
to −18 LUFS. They never turn a song up, because that could distort it, so a very
quiet recording stays quieter than the rest.

Songs of one album that play one after another are turned down together. The
album's quiet and loud songs keep their difference, and no volume changes between
them. Shuffled, or among other songs, each song has its own level.

**Even volume** is on by default. It is on the web's queue panel and on the
player's page in the apps, and each device remembers its own choice. The volume
buttons and slider work as before.

A song plays at full volume until it has been measured. A few hundred songs take
minutes, and thousands an hour or more. The job is **Song loudness** under
Server → Jobs. A file that can't be read is tried again a day later. An album
that was downloaded before it was measured plays at full volume while the phone
is away from the server, until it is downloaded again.

## Lyrics

**Lyrics** in the music bar, or on the player's page in the apps, shows what the
song says (D153). With timed lyrics the line being sung is marked and kept in
sight, and pressing a line plays from there. Scrolling by hand stops the
following, and **Follow the song** starts it again. The page goes along with the
queue.

Parlour reads them from your files, in this order:

1. An `.lrc` file with the song's name beside it: `02 Kelp.lrc` for
   `02 Kelp.flac`.
2. The song's own tags: `SYNCEDLYRICS`, `LYRICS` or `UNSYNCEDLYRICS`, or an
   MP3's lyrics.

Either may be timed (LRC) or plain text. They are read when someone opens them,
so a new or changed file shows without a scan. A downloaded album keeps the
lyrics it had when it was downloaded, for reading without the server. Parlour
doesn't look lyrics up online.

## On the web

One player serves the whole site, so music plays on from page to page. It stops
when someone signs out or switches profile, and pauses when a film, a book or a
radio station starts. The queue lasts until the page is reloaded.

Media keys and the lock screen belong to whichever player started last.

## In the apps

The apps have the same lists, queue, shuffle, repeat and likes, and follow the
web player's rules (`MusicPlayer.kt`, `Music.kt`). Music goes on in other apps
and with the phone locked, where the lock screen has next and previous buttons.
A song whose address is ready starts without asking the server first, because
iOS suspends an app that is silent for long.

On Android the app looks for a FLAC decoder and tells the server when it has one
(`plays=flac`). Android has had to include one since 8.1. Older devices, such as
the first Fire TV sticks, get an AAC copy.

One thing plays at a time: starting a book, an episode or a station closes the
queue, and the other way round. A film or a TV channel only pauses it. The queue
lasts until the app is closed.

Songs follow each other without a gap, so live albums and mixes run through
(D150). A short silence remains when the server is still making the next song's
AAC copy, and on Next or Previous. On the web there is always one.

## Playlists

Songs go into playlists as books and episodes do: each is one profile's, in one
library. A playlist holds a song once. Adding an album appends its songs in
album order and skips those already there. A song whose file is missing isn't
shown or counted, and returns to its place when the file does.

On the web and in the apps, a library's **Playlists** view lists them. Add one
song from its ⋯ menu, or a whole album from its page. Playing a song goes on
through the list, and **Play** and **Shuffle** start all of it. In the apps, a
song's ⋯ menu on the playlist's page also moves and removes it.

## Downloads

**Download to this device** on an album's page keeps the whole album on an
iPhone or an Android phone (D149). **Downloads** opens it, also from the first
screen when there is no server. Its songs then play from the phone everywhere,
in playlists and queues too.

Each song is the file the app would stream, so a FLAC album takes as much room
on the phone as on the server. The songs a phone can't play come as AAC copies,
which the server makes first. When the album changes on the server, the phone
offers the update.

## What music leaves out

- **Plays and likes without the server aren't sent later.**
- **Only albums can be downloaded**, not a single song or a playlist.
- **No online lookups.** Titles, artists and covers come from your files only.
- **No parental ratings.** Music files carry none. A profile hears music when it
  has been given the library, and none otherwise.
- **Home and the older search lists have no albums**, because an app from before
  music couldn't open one. Search answers them in a `music` list of its own.
