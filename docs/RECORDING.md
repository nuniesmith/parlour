# Recording live TV: design (2026-12-24)

**Skipped for now, maybe later. Nothing is built.** Recording was decided out
on 2026-11-29 (D42 (e)), because the indexers already bring in anything worth
keeping. The owner looked at it again and skipped it on 2026-12-25, as a feature
that might be nice to have. D42 (e) stands; building this would reverse it. Code
was read at `c706369`.

**Recommendation:** build it only if there are programmes the indexers don't
have, such as local news, sport or community channels. For films and series,
an indexer's file is smaller, has no adverts and isn't cut off at the ends.

If the answer is yes, press **Record** on a programme in the guide. When it
ends, it is an ordinary title in a Recordings library, so playing, resuming,
search and downloads work on every platform without new code there. Broadcast
captions are carried inside the picture; whether Parlour can show those is
unchecked.

## Questions to answer before building it

1. **What would you record?** If nothing comes to mind, I recommend leaving
   D42 as it is.
2. **Where should recordings go?** Recommended: a new folder on Sullivan that
   only Recordings may write to. The rest of the media stays read-only, as now
   (D139). Oryx's own disk is 455 GB and shared with its other services, so it
   holds only the recording in progress.
3. **Who may record?** Recommended: every account that has the Live TV library,
   with a switch for each account under Server → Users, as for podcast downloads
   (D140).
4. **How long are they kept?** Recommended: until someone deletes them, with a
   limit for the whole folder, 500 GB at first. When it is full, new recordings
   don't start and an admin gets a notice. Parlour doesn't delete by itself.
5. **Single programmes, or series too?** Recommended: single programmes first,
   then "Record every episode" once those have proved reliable.

## What it costs

| Channel | One hour | 500 GB holds |
|---|---|---|
| Internet channel at 5 Mb/s | 2.3 GB | 220 hours |
| Antenna HD at 12 Mb/s | 5.4 GB | 93 hours |
| The most an antenna channel can send, 19.4 Mb/s | 8.7 GB | 57 hours |

These follow from the bit rates. The household's own channels haven't been
measured. A recording is copied as it is broadcast, so it needs no graphics
card.

**It holds a tuner or a connection** for as long as it runs, like a viewer.
Watching the channel that is being recorded takes no second one, because all
viewers of a channel share one stream today.

## How it works

**The recorder is a viewer that never leaves.** `live_runner.rs` already opens
the channel, tries its other streams when one fails, respects the source's limit
and writes 4-second pieces. It deletes each piece after about 24 seconds. The
recorder keeps the channel's run alive and copies each finished piece to its own
folder first. At the end FFmpeg joins the pieces without converting them, checks
that the file plays, moves it to the Recordings folder and starts a scan.

**It starts 1 minute early and ends 3 minutes late.** Guides are rarely exact.

**It follows the guide.** A refresh replaces a channel's programmes, so a
recording stores its own copy of the title and times. After each refresh it
looks for the same title on that channel within 3 hours and takes over its new
times. If the title is gone, it keeps the old times and says so on its page.

**When all tuners are busy, it doesn't throw anyone out.** It tries again until
the programme ends and keeps what it got. The guide warns when a new recording
overlaps others on a source that can't carry them all.

**A gap doesn't end it.** After a lost signal or a server restart it goes on and
joins the parts. Merging to `main` restarts Parlour (D118), so a merge during a
recording leaves a gap of about the length of the restart. The page lists gaps.

**Names.** With an episode number in the guide, the file is
`Title/Season 02/Title S02E05.mkv`. Without one it is
`Title/Title 2026-12-24 20.00.mkv`. The scanner doesn't read dated episodes yet:
that is step 2 in [EDITIONS-AND-PARTS.md](EDITIONS-AND-PARTS.md), and has to come
first. The guide's title, description and picture are kept, since news and sport
are seldom in TMDB or TheTVDB.

## What it doesn't do

- **No pausing or rewinding live TV** beyond the 24 seconds there are today.
- **No skipping adverts.**
- **No recording of protected channels.** A tuner marks them, and they can't be
  watched in Parlour either.
- **No recording of radio.**

## Build order

Each step is one PR with tests on a fresh database and the stand-in broadcaster
the Live TV tests use.

1. **Dated episodes in the scanner**, from the editions design. *Done when* three
   dated files are three episodes in order, and each plays.
2. **The recorder**, started by an admin through the API. *Done when* a recording
   survives a lost stream and a server restart, a second viewer needs no second
   tuner, and the finished file plays from start to end.
3. **Record in the guide** on the web, with a page of what is planned, running,
   finished and failed. *Done when* a moved programme is still recorded whole,
   and a full folder or busy tuners give a clear message.
4. **The same in the apps.**
5. **Every episode of a series**, without recording a repeat twice.
6. **One evening on Oryx** with a real channel before it is called done.

Steps 2 and 3 need the new folder on Sullivan, shared so that Parlour can write
to it. That is a change in the `oryx` and `sullivan` repositories.
