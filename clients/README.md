# Parlour clients

Thin clients only: connect to a Parlour server, browse, play.
All catalog, users, and transcoding live in the Rust server.

The apps sign in over HTTPS only, so your server needs an HTTPS address.
There is no public demo server and no public TestFlight; the owner's household
uses a private one. **The Android and Fire TV apps haven't run on a real
device yet.** If you try one, the checks below say what to look at, and a
[GPU or device report](https://github.com/nuniesmith/parlour/issues/new/choose)
tells us how it went.

The general client supports several addresses, tried in order:
**LAN -> Tailscale -> public** (see `docs/ARCHITECTURE.md` §3).

## Admin Stop on native video players

While playing on iOS, Android or Fire TV, stop the session from Now Playing
on the web. Check both a buffered stream and one fetching new segments.
The player should explain the admin stop without retrying on another address.
Reopen the title and check the saved position. Separately interrupt the network
without stopping the session: Android should still try another saved address.

## Android phone (N1–N3)

Use JDK 21, Gradle 8.14.3 and Android SDK 35 with `ANDROID_HOME` set.
From `clients/spike`, run `gradle jvmTest :phone:testMobileDebugUnitTest :phone:assembleMobileDebug`.
The phone APK appears under `clients/android/build/outputs/apk/mobile/debug/`.
It installs separately from the offline `:android` audio prototype.

Install the matching server first. Enter its HTTPS origin without a path,
sign in and select a profile. The phone remembers one account per origin.
Forget removes the local copy; revoke the sign-in in web Settings → Devices.
The phone skips HTTP entries, even on a private network. Sign in again after
changing the address list. No Google Play Services dependency is required.

The phone has the same tabs as iOS (D162): **Home**, **Search**, **Live TV** when
the profile has it, **Downloads** and **Settings**. Back from a tab leads to Home.
Check that the tabs hide while you type and return when you drag the page, and that a
book playing stays in its bar above them. A Fire TV has no tabs: Home keeps its buttons.

**Search** finds titles, episodes and people as you type, and offers recent
searches before that, as on iOS. A library is a grid
of posters, loaded 60 at a time as you scroll, with four sort orders and the
same filters as iOS (D127). Details show the artwork, rating, length, genres,
cast and similar titles. Check that a large library scrolls smoothly and keeps
its place after Back, and that a filter stays on when the order changes.

Check Home, search and a series down to an episode. Try a direct MKV with
embedded PGS and multiple audio tracks, then an HLS conversion. **Audio** in
the player's bottom row changes the track in both; a converted stream can lose
PGS captions. Leave after 30 seconds and reopen to check progress.
Switch networks during playback to check that a new plan starts near the
old position. The app retries other matching origins once each.

Dragging the time bar shows a picture of the place above it, once the server has
made them in its off-peak window (D90). Drag slowly and quickly through a whole
film. The pictures should keep up, and match where playback then starts.

The player follows the profile's skip and autoplay preferences with the same
`PlayerGuide.kt` as iOS; `Viewing.kt` runs it and `Watch.kt` draws it (D128).
The unit tests use a stand-in for the player, so check on a phone: skip an
intro, let the card start the next episode, change the audio track and captions
in the middle, and watch until "Still watching?" after three episodes nobody
touched. Go to the phone's home screen during playback: the video shrinks,
goes on to the next episode, and pauses when its window is closed. When the
last episode ends in that window, it should go away. Start sound in another
app and unplug headphones: both pause the video. The screen stays on.

An audiobooks library has the shelves, search, series, authors and book page
iOS has. A book resumes where any client left it. It keeps playing while you browse, in
other apps and with the phone locked. The rules are in `BookPlayer.kt`;
`Narration.kt` plays the files and `BookScreens.kt` draws them (D129). The unit
tests use a stand-in decoder, so check on a phone: play a book with several
files, lock the phone and let it cross from one file to the next; use the
notification's and a headset's buttons, and drag its time bar, which covers the
chapter. Swipe the app away while it plays, then open it again from the
notification. Take a call, start sound in another app and unplug headphones:
each pauses the book. Play an MP3, an M4B, an Opus and a FLAC book; the FLAC may say
"Preparing…" first. Start a video: the book pauses and its notification goes.
Set the sleep timer and lock the phone. Then switch profiles: the book stops.

A podcasts library lists its shows; **Current** leaves out those with nothing
left to hear. An episode plays in the same player, with speed kept per show and
15 seconds back. One the server hasn't downloaded plays from its publisher,
over HTTPS as on iOS (D123). Check a downloaded episode and one from its
publisher: real publishers often redirect several times, and a hop to plain HTTP
fails. Seek in both, tap a link in the notes, and look at a show's artwork on the
lock screen.

**Download to this device** and **Downloads** work as on iOS (below), on phones
only (D136). Android's download manager fetches the files; `Downloads.kt` checks
and keeps them. The unit tests use a stand-in for it, so check on a phone:
download a long book on mobile data, lock the phone, swipe the app away and see
the notification go on. Open the app: the book should say **On this device**.
Remove one while it downloads: its notification goes. Then turn on flight mode,
reopen the app, open your downloads from the first screen, listen with the phone
locked, and see the place on the web once you are back online. Downloading needs
Tailscale to cover every app, which it does unless you left some out.

Films and episodes of shows can be kept too, by the rules under iOS below. Files
over 200 MB stay in the app's shared-storage folder (D144). On a phone, check a
film over Wi-Fi with the phone locked; start one on mobile data and see it wait;
switch its sound; then watch in flight mode and see the place on the web later.
Remove it and see the space come back.

**Transcript**, **Said in podcasts** and the support links work as on iOS
(below). Search for something said, open it, and press **Play from**. Check that
the marked passage keeps up with the voice, that a scroll stops the following,
and that a support link opens the browser.

**Boost this show** works as on iOS (below), on phones only.

Playlists and collections are where iOS has them, with the same rules (below).
As an admin, make a collection, add a book to it and delete it: the app should
show each change once you tap Done. Check that the keyboard leaves the name fields in sight. Move an entry twice,
then remove the last one: the playlist goes with it.

**Your listening** is under Settings, as on iOS. Check that a session from
late in the evening counts for that day and shows the phone's own time, then
load older sessions, open one and go back: they should still be there.

**The TV button** works as on iOS (D190), below. The unit tests use a stand-in for
the other side, so check it between a phone and a TV
([steps](../docs/HARDWARE-CHECKS.md)).

Marks, ratings, recommendations, genre picks and **Preferences** work as on iOS
(D124). Check that a film marked watched on the phone is marked on the web, that
one rated **Not interested** leaves Home's recommendations, and that a row hidden
or moved in Preferences changes Home here and on the web.

**Discover** and **Requests** work as on iOS (D125). A request from an account
with auto-approval can start a download, so check with one that needs approval:
ask for a film and for one season of a show, and find both under **My requests**
here and on the web. As an admin, open **Review everyone's requests**, sign in
and decline them. Posters should load, and "Available" should show on Home when
a request arrives, until you dismiss it.

Music works as on iOS (D147), below. The notification and the lock screen have
previous and next. On a phone, check an album with the screen off for several
songs, a FLAC one among them, and those buttons; on a Fire TV, play an album with
the remote, open the player from the bar at the bottom, take a song out of the
queue, and come Back to the song you pressed. Then play a live album or a mix
whose songs run together: there should be no gap (D150). Shuffle old and new
albums: they should sound equally loud, until you turn **Even volume** off (D152).
Open **Lyrics** for a song that has them: the marked line should keep up, and the
remote should be able to pick a line and play from it (D153).

Live TV, the guide and radio work as on iOS (D126). `LiveWatch.kt` plays a
channel and `LiveScreens.kt` draws the rest. The unit tests use a stand-in
decoder, so check on a phone: watch a channel for some minutes, change channel
a few times quickly, and turn the phone. Pause for ten seconds and for a
minute: after the longer pause it goes on live. Try an MPEG-2, an HEVC and a
Dolby channel: each should play. One the phone can't decode takes some seconds
more, because the server converts it (D151). Go
to the phone's home screen: the picture shrinks, and closing its window frees
the tuner. Scroll the guide sideways and to another day. Play a radio station,
lock the phone, use the notification's button, and take a call: the station
should come back by itself. Stop it and check in Now Playing that it has gone.
Then start a book: the station stops.

Admin accounts find the web admin's pages under **Settings → Server** (D120),
with its own sign-in that lasts 30 days, until Sign out there or
Forget. Back goes back a page, then closes it. Downloads ask where to save.
The unit tests use a stand-in for the web view, so check on a phone: sign in and
choose a profile, and the admin pages should open; delete an export and try both
answers; download one and open it; import an OPML file; reopen the app and see
that the admin sign-in is kept; then Forget and see that it is gone.

## Fire TV (N8)

With the same SDK, run `gradle :phone:testTvDebugUnitTest :phone:assembleTvDebug`
from `clients/spike`. Use the TV APK, not the mobile one. On a trusted
network enable ADB debugging in Fire TV Developer Options. From the repo
root, substitute the TV's local address and approve the prompt on the TV:

```sh
adb connect TV_ADDRESS:5555
adb -s TV_ADDRESS:5555 install -r clients/android/build/outputs/apk/tv/debug/phone-tv-debug.apk
adb disconnect TV_ADDRESS:5555
```

Turn off debugging. Open Parlour from Apps, enter the HTTPS server and
sign in with the remote. Check the gold outline moves between profiles,
libraries and posters. Press Select on a poster, then Back to return to it.
In a library, hold Down past the first 60 titles: more should load before the
end. Choose and clear a filter, and search with the TV's own keyboard.
Check playback, seeking, subtitles, audio and resume on direct and HLS
titles. Watch a full episode and check for stalls or app restarts.
Move along the time bar with Left and Right: a picture of the place shows above
it, once the server has made them.
When Skip or the next-episode card appears, it should have the gold outline, so
Select uses it. Up, Down and Play/Pause should still reach the player, and the
outline should return to the button once the player's controls go away. Let an
episode end by itself and check that the card can still be reached.
Play an audiobook, go down through its chapters and back up, and leave the page:
the bar at the bottom should be reachable with Down. Do the same with a podcast
episode that has long notes: the remote stops at each paragraph. Open a transcript
and press Select on a passage to play from it. The outline should move along with
the voice until you press Up or Down; **Follow playback** starts that again. Move a playlist entry
with its ⋯ button: the outline should stay on that entry, and go to the next one
after Remove. Name a playlist with the TV's keyboard. From a
book, go up to its author and series and back. In **Your listening**, Down
should reach the 14 days, the lists and Load older. Mark and rate a film: the
outline should stay on the button you pressed. In **Preferences**, turn the
countdown off and on, type a language with the TV's keyboard and save it, and
move a Home row up to the top: the outline should move with the row. In **Discover**, open a show, choose a
season and go down to Request; Back should return to the show. In **Requests**,
search with the TV's keyboard and go down through the results. In a Live TV
library, open **Guide** and go right, then down: the outline should stay at the
same hour. Watch a channel: Up and Down change it, Select pauses, and Back
returns to where you were. Star a radio station and check that the outline stays
near it. The time bar only shows the
place; use −30 s, +30 s and the chapters. Press Home on the remote and check
whether the book goes on, and whether Play/Pause on the remote still works it.
Then make a phone the TV's remote (D190,
[steps](../docs/HARDWARE-CHECKS.md)).

## Phone clients — D56
The phone apps share Compose screens and rules in Kotlin and use each
system's own player. The shared code is still in the folder of the
[KMP0 spike](spike/README.md) that tried this first.

## iOS (S1)

On an Apple Silicon Mac with JDK 21, Gradle 8.14.3, Xcode and a booted
iOS 17.2+ simulator, run from `clients/spike`:

```sh
gradle jvmTest linkDebugFrameworkIosSimulatorArm64
bash ios/simulator.sh phone
```

Enter one HTTPS origin without a path. Sign in, choose a profile and enter
its PIN if required. Home has the same rows as on the web, in the profile's order
(D167). A row's heading with a › opens the page it is a part of, and the picture in
the corner opens **Settings**. Pull Home down to load it again; it also does that
when you come back after five minutes. Hide **Libraries** in **Settings → Home
Screen**: they should then be under **Search**.
The device token and advertised addresses stay in Keychain. **Settings → Switch
profile** offers the account's profiles again without signing in. Start a book
first: it goes on until another profile is chosen, and its place is saved for the
one who heard it. **Change server** returns to the saved servers. Reopening checks
the server ID over HTTPS in LAN, tailnet, public and original address order before
sending the token. Forget removes the local entry. Revoke devices in web
Settings → Devices.

Search finds titles, episodes and people as you type. Before you type, it
offers the profile's recent searches, the same ones as on the web; a search is
kept once you open something it found. A library is a grid of
posters, loaded 60 at a time as you scroll, with four sort orders and filters
for unwatched, favourites, genre, rating and year, and type where a library
holds both movies and series (D127). A tick marks what the profile watched, and a number the
episodes left. In title order, tap or slide down the letters at the side to start
there; on Fire TV use the **Letter** filter (D163). Mark an episode watched, go
back, and check that its tick and the counts behind it changed. Details show the artwork, rating, length, genres, cast and
similar titles.

Open a movie or episode from Home, Search or a library. A show's page has a Play
button for the next episode the profile hasn't watched. Play resumes the HLS
stream with the profile's default captions. The speech-bubble button changes
the audio track or captions during playback. Done or the system ✕ closes the
player. Check progress on another client after ten seconds and again after Done.
Captions display plain text without positioning or styling.

On an iPhone, play a 4K HDR film on Wi-Fi: its picture should go out as it is, and
converted on a mobile network (D176). Pause a converted film for three minutes. Play
should go on within seconds, and a jump in the time bar should land where you let go.

The profile's skip and autoplay preferences apply as on the web (D22 to D24):
Skip buttons or automatic skips, a 10-second next-episode card, and "Still
watching?" after three episodes nobody touched. The rules are in
`PlayerGuide.kt`; `App.swift` draws them (D121). Picture-in-picture keeps
playing outside the app and goes on to the next episode, but shows no captions
or buttons of ours. iPhone simulators don't offer it; use an iPad simulator.

**The TV button**, on Home and beside Play, lists the TVs that have Parlour open
with the same profile (D190). Choose one, and the films, episodes, extras and channels
you play start there. The bar at the bottom opens the buttons for pausing, moving,
the next title and stopping. **Disconnect** plays on the phone again, and the TV goes
on. The rules are in `Remote.kt`; the TV's side is `TvSet.kt` in the Android app.

An audiobooks library opens on its shelves. **Books**, **Series** and **Authors**
list and search them, and **Collections** has its playlists and collections. The
⋯ on a Continue listening cover hides the book there or marks it finished. A book resumes where any client left it. The player goes from file to
file, and keeps playing while you browse, in other apps and with the phone
locked. A video pauses it. Speed is remembered per book on this phone; the
sleep timer counts playing time. Files AVPlayer can't read play from the
server's AAC copy, so the first play may say "Preparing…". The rules are in
`BookPlayer.kt`; `App.swift` plays the audio (D122). Simulators don't show
the lock-screen controls: check those on an iPhone.

A podcasts library lists its shows; **Current** leaves out those with nothing
left to hear. An episode has a dot while it is new, then a ring that fills, then a
tick. Its row plays it, and marks it from the ⋯. It plays in the same player, with
speed kept per show and
15 seconds back. One the server hasn't downloaded plays from its publisher,
always over HTTPS: iOS refuses plain HTTP, so a publisher without HTTPS plays
only once the episode is downloaded. Notes show text and links, never the
publisher's pictures (D123).

**Transcript** on an episode's page opens what it says, once the server has
fetched it. Tap a time to play from there. The passage being spoken is marked
and kept in sight until you scroll; **Follow playback** starts that again. A
transcript without times can only be read. Search lists what was **Said in
podcasts**, and a result opens the transcript there without playing it. Show and
episode pages list the feed's support links, which open in the browser. The
rules are in `Transcripts.kt` (D133).

**Boost this show** appears when the feed says whom to pay (D155,
[how it works](../docs/PODCAST-PAYMENTS.md)). It spends real money. To try it,
make a wallet connection with a limit of a few hundred sats, and send the
smallest sum the show accepts. Check the wallet's own list against **What you've
sent**. Then send one, close the app at once, open it again, and check that the
wallet shows one payment, not two.

**Sats while you listen** is on the same page, off until you turn it on for a
show (D156). Try it with 1 sat a minute and a limit of 20: play eleven minutes
with the phone locked, and see one payment of 10 sats in the wallet.

**Download to this device** on a book's or an episode's page keeps it for
listening without the server; **Downloads** lists them (D135). iOS
fetches the files itself, also while the app is closed. Swiping the app away in
the app switcher stops it; open the app again and it goes on where it stopped, as
it does after a lost connection (D177). An episode the server only streams is
downloaded there first (D140); keep the app open until the percentage shows. Each file must match the server's SHA-256.
Without a server, the sign-in screen opens a profile's downloads, after its PIN
if it has one. Your place and listening time are kept and sent when the server
is back; the newest place wins. The rules are in `Keep.kt`. On an iPhone, check
a large book on mobile data with the phone locked, then turn on flight mode,
reopen the app, listen, and see the place on the web once you are back online.

Films and episodes of shows have the same button (D141, D143). They wait for
Wi-Fi unless you choose **Download now anyway**. The server first converts one
that is over 5 Mb/s, or whose picture the phone can't show (D146). That takes
minutes, and waits while someone watches a converted video. You can close the
app meanwhile; the download starts when you open it again. A
kept one plays from the device with its text captions, Skip buttons and saved
place. The next episode follows only when it is kept too. On an iPhone, check a
film over Wi-Fi with the phone locked; start one on mobile data and see it wait;
play an HEVC one and one with several languages; then watch in flight mode and
see the place on the web later.

An album of music has the button too (D149), and downloads on any network. Its
songs then play from the device, also from a playlist. On a phone, keep a FLAC
album, turn on flight mode, open it from the first screen and listen to several
songs with the phone locked. Plays and likes made offline aren't sent later.

**Download next 3 episodes** on a show's page keeps the next three this profile
hasn't watched, and lists what became of each (D145).

The names on a book's page open its series and authors. An author's page keeps to
the library it was opened from. **Your listening** under **Settings** shows the profile's totals, last 14
days, books, shows and sessions from every device, with days counted in the
phone's time zone.

Playlists sit above a podcasts library's shows, and have a view of their own in
a library of music, films or shows. A playlist belongs to one profile and
one library, except that films and episodes from all of them go in the same
ones (D189). **Add to playlist** is on every book, episode and album page
and in a song's ⋯ menu, and **Playlist** is among a title's marks: on a season
or a show it adds every episode. The ⋯
button beside an entry moves or removes it, and removing the last one deletes
the playlist. Songs, films and shows' episodes play on through the list. A book
or a podcast's episode opens its own page: as on the web, nothing plays those
through.
Admins change collections on the web's own pages, which **New collection**,
**Edit collection** and a book's **Add to collection** open (D120).

A title's page has its marks in a row under Play: **Watched** and **Favourite**,
and on films and shows a thumbs up, thumbs down or **Not interested**. Tapping one
again clears it. **Watched** on a show or season asks first, then marks every
episode in it; check that the season's ticks and the show's count change (D165). Home has recommendations, and asks for up to five genres until the
profile has watched or rated enough. **Settings** sets playback,
subtitles, the profile's name and colour, and Home's rows, each on its own page. The server keeps
all of it, so the web shows the same. Change a PIN, or add and delete
profiles, on the web (D124).

**Discover** shows worldwide picks from TMDB, and **Requests** finds a film, show
or book to ask for and lists the profile's own requests. A show is asked for by
season. Home says when something arrived. When the server refuses, the app shows
its reason, such as the request limit. Admins approve through **Review everyone's
requests**, which opens the web page in Server admin (D125).

Home's **On now** row opens a channel that has a programme on (D164).
A Live TV library lists its channels with what is on now and next, and
**Guide** shows today and up to seven days ahead. Tap a channel to watch it, or
a programme to read about it. CH − and CH + change channel in the player. A
radio library lists its stations, with this profile's favourites first. Radio
keeps playing while you browse, in other apps and with the phone locked; Stop
frees its tuner. Search finds channels and stations too. A channel the phone
can't decode, such as MPEG-2 or HEVC, takes some seconds more to start, because
the server converts it (D151). The rules are in `Live.kt`;
`App.swift` plays the streams (D126).

A music library lists its albums, artists and songs (D147). Tap a song to play
the list from there, and its heart to like it. Its ⋯ button plays it next, adds it
to the queue, puts it in a playlist or opens its artist. The bar at the bottom opens the player, with the queue,
shuffle and repeat. Search finds music too. On an iPhone, check an album with
the phone locked for several songs, the lock screen's next, previous and
scrubber, a phone call in the middle of a song, and unplugged headphones; then
switch between music, a book and a radio station. Play a live album or a mix
whose songs run together, also with the phone locked: there should be no gap (D150).
Shuffle old and new albums: they should sound equally loud, until you turn
**Even volume** off (D152). Open **Lyrics** for a song that has them: the marked
line should keep up with the song, also after you tap another line (D153)
([how it works](../docs/MUSIC.md)).

Admin accounts find the server's pages under **Settings → Server** (D120), such as
Users and Jobs. Each opens that page of the web admin, with its own username and password, because a device token is never an
admin. The sign-in lasts 30 days, until Sign out there, or until Forget.
Confirmations appear as alerts and downloaded files open the share sheet.
Sign-ins saved by older builds show them to everyone; the server still
refuses accounts that aren't admins.

Use `bash ios/simulator.sh spike` for the separate offline audio prototype.

### iOS network check (S3)

AVPlayer chooses the HLS rendition. Ordinary Wi-Fi has no app cap. On connections
iOS marks expensive (typically cellular or a personal hotspot), AVPlayer targets
at most 3 Mbps: 720p when the server's card makes HEVC, otherwise 540p (D191).
This is a preference, not a data limit. A single rendition above that rate can
still play. The player may wait before starting to avoid stalls.

On an iPhone, play a multi-rendition title with options above and below 3 Mbps.
Switch from Wi-Fi to cellular and back without restarting playback. Check the
requested renditions in server logs after buffered segments drain. On stable
cellular, note startup time and stalls. Keep automatic buffering unless repeated
stalls justify comparing a 60-second forward buffer on the same route and title.
