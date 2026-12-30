<script lang="ts">
  import { canPip, togglePip } from '$lib/pip';
  import { onMount, onDestroy, tick } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import Hls from 'hls.js';
  import { api } from '$lib/api';
  import { Autoplay } from '$lib/autoplay';
  import { deviceCaps } from '$lib/caps';
  import NextEpisodeCard from '$lib/NextEpisodeCard.svelte';
  import { isPlayerKey, keepFocus } from '$lib/playerKeys';
  import { QoeMeter, startEstimateBps, type QoeReport } from '$lib/qoe';
  import {
    Ladder,
    hlsFault,
    outOfTries,
    videoFault,
    vodHlsConfig,
    wholeFilm,
    type Fault,
  } from '$lib/recovery';
  import { tv } from '$lib/tv';
  import {
    STUCK_MS,
    asSentence,
    hlsErrorMessage,
    mediaErrorMessage,
    mediaLengthMs,
    planLine,
    playlistEnded,
    playlistErrorMessage,
    playlistSeconds,
    pollOutcome,
    preparingLabel,
    readyToStart,
    stuckMessage,
  } from '$lib/remux';
  import { formatSegmentTime, previewParam } from '$lib/segments';
  import {
    SKIPPED_NOTICE_MS,
    SKIPPED_NOTICES,
    SKIP_LABELS,
    Skipper,
    playerSkipMode,
    runsToEnd,
    skipLanding,
  } from '$lib/skip';
  import { StillWatching, watchForViewer } from '$lib/stillWatching';
  import { tileAt, timeAt } from '$lib/trickplay';
  import { carryView, releaseView } from '$lib/viewKey.svelte';
  import {
    deviceLabel,
    episodeLabel,
    formatDurationMs,
    inPlaylist,
    type ItemDetail,
    type MediaSegment,
    type PartFile,
    type PlaybackInfo,
    type PlaylistDetail,
    type RailItem,
    type SegmentKind,
    type SubtitleTrackInfo,
  } from '$lib/types';

  let detail = $state<ItemDetail | null>(null);
  let info = $state<PlaybackInfo | null>(null);
  let error = $state<string | null>(null);
  let video = $state<HTMLVideoElement | null>(null);
  let hls: Hls | null = null;
  let started = $state(false);
  // T20: what the player says while a remux is being prepared, and why
  // playback stopped, if it did.
  let preparing = $state<string | null>(null);
  /** T5: the picture subtitle the viewer chose for this item, drawn
   *  into the video by the server; null for none. */
  let burnChoice = $state<string | null>(null);
  let playError = $state<string | null>(null);
  // T20: the remux's playlist is still growing (no #EXT-X-ENDLIST yet).
  // Until it ends the browser measures only the part listed so far, so
  // the file's length from playback-info stands in (`mediaDurationMs`).
  let growing = false;
  // Bumped by every attach, so a watcher of an earlier stream stops.
  let attachSeq = 0;
  let progressTimer: ReturnType<typeof setInterval> | null = null;
  // The start report for the episode playing now has gone out.
  let reported = false;
  // T24 (D65): the recovery ladder and the quality meter for the episode
  // playing now; a roll starts both afresh. While a reload is under way,
  // `reloadingAt` is where it goes on from: reports send it, since the
  // player's own playhead is back at 0 meanwhile. `recovering` says what
  // the player is trying, until the video plays again.
  let ladder = new Ladder();
  let lastGone: string | undefined;
  let meter = new QoeMeter();
  let reloadingAt: number | null = null;
  let recovering = $state<string | null>(null);
  /** Whether the browser's word that its chip plays HEVC has held (D191). */
  let hevcPlays = true;
  // The page's own seek to where playback starts (a resume, a preview, a
  // reload) is no viewer's seek: a stall it lands in goes on counting.
  let ownSeek = false;
  // Pause events seen. A media reset or reload pauses the video without
  // one, so one during a recovery is the viewer's own, and stands.
  let pauseEvents = 0;

  // The item this page opened on. A roll (SEG6) swaps later episodes
  // into this same page, so after the first load everything reads
  // `info` and `detail` instead.
  const itemId = page.params.id ?? '';
  // The path the root layout mounted this page under (`$lib/viewKey`).
  const mountPath = page.url.pathname;

  /** The playlist this plays from (D189), which stays in the address. */
  const from = page.url.searchParams.get('playlist');
  const playlist = from ? api<PlaylistDetail>(`/api/v1/playlists/${encodeURIComponent(from)}`) : null;

  // SEG4 "Preview from here" (D21): `?preview=<ms>` opens the player
  // at that time and reports nothing — no start, progress or stopped
  // report, so no watch position, played mark, play count, Now Playing
  // session or activity line. Read once: the mode never changes while
  // this page plays.
  const previewMs = previewParam(page.url.searchParams.get('preview'));

  // The id the server gave this playback session, sent back on
  // every later report so two tabs on one item stay distinct.
  let sessionId: string | null = null;
  // The file and the place in it that were last saved. A player that
  // stands still, or closes hours later, says so: another device may
  // have moved on since (D173).
  let saved = '';
  // An admin ended this session from the Dashboard (UI3).
  let stoppedByAdmin = $state(false);

  // SEG5 skip (D22): the item's segments under the profile's mode,
  // which playback-info sends with them (a preview always gets the
  // button and never skips by itself). Nothing is offered or skipped
  // until the opening seek — resume or preview — has happened, so a
  // segment at 0:00 isn't skipped on the way to the resume point.
  let skipper: Skipper | null = null;
  let positioned = false;
  // The captions to start with aren't on yet (`startCaptions`).
  let captionsDue = false;
  // The captions as they were when the stream was loaded again, by id, or
  // null for none. Undefined for the ones the profile starts with (R25-85).
  let captions: string | null | undefined;
  /** The text subtitles, in the order of the page's `<track>`s. */
  const textSubtitles = $derived((info?.subtitles ?? []).filter((s) => s.text && s.url));
  let offer = $state.raw<MediaSegment | null>(null);
  let skippedNotice = $state<string | null>(null);
  let noticeTimer: ReturnType<typeof setTimeout> | null = null;
  // The stopped report for reaching the end has gone out; cleared when
  // playback starts again.
  let endReported = false;

  // SEG6 autoplay (D23): the countdown card at the credits or the end
  // of the file, and the roll into the next episode. `nextCard` is the
  // time the card has left while it is up; a timer keeps checking the
  // playhead meanwhile, since a paused or ended video sends no
  // timeupdate.
  let autoplay: Autoplay | null = null;
  let nextCard = $state<number | null>(null);
  let countdownTimer: ReturnType<typeof setInterval> | null = null;
  // A roll is under way — the old episode has been stopped, the next one
  // is loading — and where to; or why it could not start.
  let rolling = $state(false);
  let rollingTo = $state.raw<RailItem | null>(null);
  let rollingPart = $state<number | null>(null);
  let rollError = $state<string | null>(null);
  let destroyed = false;

  // SEG7 still watching (D24): once the countdown has rolled three times
  // in a row with nobody touching the player, the card asks "Still
  // watching?" instead of counting down (`asking` while it is up). The
  // count lives as long as this page — a roll keeps it, a reload or
  // another item starts it over — and a preview never asks.
  const still = new StillWatching(previewMs === null);
  let asking = $state(false);

  // D22 full screen: the whole player area, so the Skip button and the
  // notice stay in view. The <video>'s own full-screen button would show
  // the bare video, so Chromium-based browsers lose it: `controlslist`
  // turns it (and double-click full screen) off, which in Chrome only
  // greys the button out, and the `::-webkit-media-controls-…` rule
  // below hides it. Firefox and Safari keep theirs. Where the player
  // area can't go full screen (iPhone), nothing is hidden.
  let wrap = $state<HTMLDivElement | null>(null);
  let fullscreen = $state(false);
  const canFullscreen = document.fullscreenEnabled;
  // L10: in a floating window (picture-in-picture).
  let pip = $state(false);
  $effect(() => {
    const v = video;
    if (!v) return;
    const enter = () => (pip = true);
    const leave = () => (pip = false);
    v.addEventListener('enterpictureinpicture', enter);
    v.addEventListener('leavepictureinpicture', leave);
    return () => {
      v.removeEventListener('enterpictureinpicture', enter);
      v.removeEventListener('leavepictureinpicture', leave);
    };
  });
  // The full-screen button fades with the browser's own controls: shown
  // while paused, and for a few seconds after playback starts or after
  // pointer / focus activity in the player.
  let paused = $state(true);
  // T28 (D90): the scrub bar, when the file has thumbnails. The browser's
  // own timeline can't show what is under the pointer.
  let playMs = $state(0);
  let scrubWidth = $state(0);
  let hoverMs = $state<number | null>(null);
  let idle = $state(false);
  let idleTimer: ReturnType<typeof setTimeout> | null = null;

  /** Report on the episode playing now; resolves once the server has
   *  answered, so a roll can send the next start report after this
   *  episode's stopped one (D23). `positionMs` stands in for the
   *  playhead: a roll out of credits that run to the end of the file
   *  reports the end. Progress only ever follows a start report. Never
   *  rejects: a report that can't reach the server is lost, as before,
   *  and must not stop a roll. */
  function report(kind: 'start' | 'progress' | 'stopped', positionMs?: number): Promise<void> {
    if (previewMs !== null) return Promise.resolve();
    if (!info || !video || stoppedByAdmin) return Promise.resolve();
    if (kind === 'progress' && !reported) return Promise.resolve();
    const sentFor = info.file_id;
    const lengthMs = mediaDurationMs();
    const at = positionMs ?? playheadMs();
    const place = `${info.file_id} ${at}`;
    const body: Record<string, unknown> = {
      item_id: info.item_id,
      file_id: info.file_id,
      transcode_id: info.transcode_id,
      position_ms: at,
      moved: place === saved ? false : undefined,
      duration_ms: lengthMs ? Math.round(lengthMs) : undefined,
    };
    if (kind === 'start') {
      reported = true;
      body.client_name = 'Parlour Web';
      body.device_name = deviceLabel(navigator.userAgent);
    } else if (sessionId) {
      body.session_id = sessionId;
      // T24: what this playback measured goes with its stopped report.
      if (kind === 'stopped') body.qoe = qoeReport();
    }
    return api<{ session_id: string }>(`/api/v1/playback/${kind}`, {
      method: 'POST',
      body: JSON.stringify(body),
      keepalive: kind === 'stopped',
    }).then(({ status, data }) => {
      // A 409 comes after the place was saved.
      if ((status && status < 300) || status === 409) saved = place;
      // Answers about an episode or a part the player has since rolled
      // on from are stale.
      if (info?.file_id !== sentFor) return;
      if (kind === 'start' && data) sessionId = data.session_id;
      // 409: the server stopped this session and revoked its stream.
      if (kind === 'progress' && status === 409) onStoppedByAdmin();
    });
  }

  /** The start report goes out once the episode is at its opening
   *  position and playing — so a resume, or a roll into a partly
   *  watched episode, reports where it really starts — then progress
   *  every 10 s. A preview reports nothing. */
  function startReports() {
    if (previewMs !== null || rolling || !positioned || !video || video.paused) return;
    if (!reported) void report('start');
    if (!progressTimer) progressTimer = setInterval(() => void report('progress'), 10_000);
  }

  /** Where playback is, in ms; during a reload, where it goes on from. */
  function playheadMs(): number {
    return reloadingAt ?? Math.round((video?.currentTime || 0) * 1000);
  }

  /** T24: the browser's frame counts, read into the meter. They start
   *  again at 0 when the media loads again (a reset, a reload), which the
   *  meter sees as a smaller count; reading them at every timeupdate
   *  makes sure it sees that before they grow past the last reading. */
  function readFrames() {
    const quality = video?.getVideoPlaybackQuality?.();
    if (quality) meter.frames(quality.droppedVideoFrames, quality.totalVideoFrames);
  }

  /** T24: the numbers so far, as the stopped report carries them. */
  function qoeReport(): QoeReport {
    readFrames();
    return meter.report(performance.now(), hls ? hls.bandwidthEstimate : null);
  }

  /** T24: the tab closing or reloading ends the session as leaving the
   *  page does, so its stopped report and the numbers still go out
   *  (`pagehide`: the page isn't destroyed then). A page the browser
   *  keeps and shows again starts a new session when it plays. */
  function onPageHide() {
    if (!reported) return;
    void report('stopped');
    reported = false;
    sessionId = null;
    ladder = new Ladder();
    meter = new QoeMeter();
  }

  function onStoppedByAdmin() {
    stoppedByAdmin = true;
    offer = null;
    setCard(null);
    if (progressTimer) clearInterval(progressTimer);
    progressTimer = null;
    video?.pause();
    hls?.destroy();
    hls = null;
  }

  /** The media's length as the browser measures it, or null while
   *  unknown. While a remux's playlist still grows, the file's own
   *  length from playback-info instead (T20, `mediaLengthMs`). */
  function mediaDurationMs(): number | null {
    if (!video) return null;
    return mediaLengthMs(video.duration, growing, info?.duration_ms ?? null);
  }

  /** The media is at its end: ended, or the playhead is there — Chrome
   *  leaves `ended` false after a seek to the end made while paused. */
  function atMediaEnd(): boolean {
    if (!video) return false;
    const durationMs = mediaDurationMs();
    return video.ended || (durationMs !== null && video.currentTime * 1000 >= durationMs);
  }

  /** Where the playhead is now → the countdown card (SEG6), the Skip
   *  button to show, or (auto mode, first time there) the segment to
   *  skip. Runs on every timeupdate, seek, play, pause and end, and on a
   *  timer while the card is up. While autoplay is on, the card stands in
   *  for Skip Credits and the automatic credits skip; after Cancel the
   *  credits get the button whatever the mode (D23). Once the media has
   *  ended no Skip button is offered: a segment's end can lie a little
   *  past the browser's end. While the count says to ask (SEG7, D24),
   *  the card asks instead of counting down, and nothing fires. */
  function checkPlayhead() {
    if (!video || !skipper || !autoplay || !positioned || stoppedByAdmin || rolling) {
      offer = null;
      setCard(null);
      return;
    }
    const ms = video.currentTime * 1000;
    const durationMs = mediaDurationMs();
    const atEnd = atMediaEnd();
    const card = autoplay.step(
      performance.now(),
      { ms, playing: !video.paused && !atEnd, atEnd, durationMs },
      still.asking,
    );
    if (card.fire) {
      // Only the rolls the countdown fires count towards asking (D24).
      still.countdownFired();
      void rollToNext();
      return;
    }
    setCard(card.remainingMs, still.asking);
    if (atEnd) {
      offer = null;
      return;
    }
    const step = skipper.step(ms, !video.paused, durationMs, autoplay.creditsRule());
    if (step.skip) {
      skipSegment(step.skip);
      showSkipped(step.skip.kind);
    }
    offer = step.offer;
  }

  /** Put the countdown card up with this much time left — or asking
   *  "Still watching?" instead (SEG7) — or take it down (null). While it
   *  is up a timer keeps checking the playhead and the count. */
  function setCard(remainingMs: number | null, ask = false) {
    nextCard = remainingMs;
    asking = remainingMs !== null && ask;
    if (remainingMs !== null && countdownTimer === null) {
      countdownTimer = setInterval(checkPlayhead, 250);
    } else if (remainingMs === null && countdownTimer !== null) {
      clearInterval(countdownTimer);
      countdownTimer = null;
    }
  }

  /** Play now — Keep watching while the card asks — rolls into the next
   *  episode at once. It is an interaction (D24): the count starts over,
   *  and this roll doesn't count. */
  function playNextNow() {
    still.interaction();
    if (autoplay?.playNow()) void rollToNext();
  }

  /** Cancel — Stop while the card asks, which does exactly the same
   *  (D24) — means no card again in this playback, and the credits get
   *  the Skip button whatever the profile's mode (D23). It is an
   *  interaction too, so the count starts over. */
  function cancelAutoplay() {
    still.interaction();
    autoplay?.cancel();
    checkPlayhead();
  }

  /** Somebody at the player pressed a key, clicked, tapped, turned the
   *  wheel, or played, paused, moved the playhead or changed the volume
   *  some way the player itself didn't (`watchForViewer`, D24): the
   *  count starts over, and a card that was asking turns back into the
   *  10 s countdown. */
  function onViewer() {
    if (still.interaction()) checkPlayhead();
  }

  // The <video> is there once the item has loaded, and stays for the
  // life of the page: a roll swaps what plays in it.
  $effect(() => {
    if (video) return watchForViewer(video, onViewer);
  });

  /** "S1:E3 · Title" for the next episode, or its title alone. */
  function nextLabel(next: RailItem): string {
    return (
      episodeLabel(next.season_number, next.episode_number, next.title, next.episode_number_end, next.aired_on) ??
      next.title
    );
  }

  /** The roll (SEG6, D23), on Play now or when the countdown runs out.
   *  This episode's stopped report goes first: at the end of the file
   *  when the credits run there — as D22's Skip Credits reports it, so
   *  the episode counts as played — otherwise where the playhead is.
   *  Then the next episode loads into this same player, so full screen
   *  stays: a partly watched one from where the viewer left off, with no
   *  resume prompt, a played one from the beginning. Its start report
   *  goes out once it plays from there. The URL moves to it, replacing
   *  this history entry, without remounting the page.
   *
   *  With `part` it opens the film's next part (D159) the same way: the
   *  page, its address and the count towards asking stay as they are. */
  async function rollToNext(part?: PartFile) {
    const next = part ? null : info?.next_episode;
    if (!video || !info || (!next && !part) || rolling || destroyed) return;
    const nextId = next?.id ?? info.item_id;
    rolling = true;
    rollingTo = next ?? null;
    rollingPart = part?.index ?? null;
    rollError = null;
    offer = null;
    skippedNotice = null;
    setCard(null);
    if (progressTimer) clearInterval(progressTimer);
    progressTimer = null;
    video.pause();

    const durationMs = mediaDurationMs();
    const credits = info.segments.find((s) => s.kind === 'credits' && s.end_ms > s.start_ms);
    const inCreditsToEnd =
      credits !== undefined &&
      video.currentTime * 1000 >= credits.start_ms &&
      runsToEnd(credits, durationMs);
    if (durationMs !== null && (atMediaEnd() || inCreditsToEnd)) {
      if (!endReported) {
        endReported = true;
        await report('stopped', Math.round(durationMs));
      }
    } else if (reported) {
      await report('stopped');
    }
    reported = false;
    sessionId = null;
    ladder = new Ladder();
    meter = new QoeMeter();
    if (destroyed) return;

    // The next episode, fresh from the server: its stream, its segments,
    // its own next episode, and the profile's choices as they are now.
    // If that fails — the server refuses, or can't be reached — this
    // episode stays, paused, and the overlay says why.
    // Subtitles chosen here were this episode's tracks.
    burnChoice = null;
    captions = undefined;
    const [about, plays] = await Promise.all([
      api<ItemDetail>(`/api/v1/items/${nextId}`),
      playbackInfo(nextId, part),
    ]);
    if (destroyed) return;
    if (!about.data || !plays.data) {
      rolling = false;
      rollError = plays.error ?? about.error ?? 'It could not be loaded.';
      return;
    }
    const p = plays.data;
    hls?.destroy();
    hls = null;
    detail = about.data;
    info = p;
    skipper = new Skipper(p.segments, playerSkipMode(p.segment_skip, false));
    autoplay = new Autoplay(p.segments, p.autoplay_next && p.next_episode !== null);
    positioned = false;
    endReported = false;
    if (!part) {
      const path = `/watch/${p.item_id}`;
      carryView(mountPath, path);
      void goto(from ? `${path}?playlist=${encodeURIComponent(from)}` : path, { replaceState: true, noScroll: true, keepFocus: true });
    }
    await tick(); // the next episode's subtitle <track>s
    meter.asked(performance.now());
    try {
      await attach(p.resume_position_ms > 0 ? p.resume_position_ms : null);
    } catch (e) {
      if (destroyed) return;
      // The page is the next episode's now; nothing of the old one may
      // go on playing under its name.
      video.removeAttribute('src');
      video.load();
      rolling = false;
      rollError = e instanceof Error ? e.message : String(e);
      return;
    }
    if (destroyed) return;
    rolling = false;
    rollingTo = null;
    rollingPart = null;
    video.play().catch(() => {});
  }

  /** D22: a skip jumps to the segment's end. Credits that run to the
   *  end of the file end playback there, with the usual stopped report
   *  (played at ≥ 90 %). Playing media stops at its end by itself, but
   *  the report is sent here rather than left to `ended`: Chrome fires
   *  that after a seek to the end only while playing, so a skip made
   *  while paused would otherwise report nothing. */
  function skipSegment(segment: MediaSegment) {
    if (!video) return;
    const landing = skipLanding(segment, mediaDurationMs());
    offer = null;
    if (landing.endsPlayback) {
      video.currentTime = video.duration;
      endPlayback();
    } else {
      video.currentTime = landing.ms / 1000;
    }
  }

  function showSkipped(kind: SegmentKind) {
    skippedNotice = SKIPPED_NOTICES[kind];
    if (noticeTimer) clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (skippedNotice = null), SKIPPED_NOTICE_MS);
  }

  function toggleFullscreen() {
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    else if (canFullscreen && wrap) void wrap.requestFullscreen().catch(() => {});
  }

  function onFullscreenChange() {
    fullscreen = wrap !== null && document.fullscreenElement === wrap;
  }

  /** Pointer or focus activity inside the player shows the full-screen
   *  button again; it fades after a few quiet seconds of playback. */
  function onActivity(event: Event) {
    if (!wrap || !(event.target instanceof Node) || !wrap.contains(event.target)) return;
    wake();
  }

  /** Show the full-screen button now; it fades after 3 quiet seconds
   *  while playing. Playback starting counts too, so it also fades when
   *  nothing moved (Space, or a preview that starts by itself). */
  function wake() {
    idle = false;
    if (idleTimer) clearTimeout(idleTimer);
    idleTimer = setTimeout(() => (idle = true), 3000);
  }

  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

  /** T20: a remux answers 503 + Retry-After until ffmpeg has written its
   *  first segments, then a playlist that grows until it ends. Resolves
   *  once the playlist reaches `fromSecs` with room to spare, or has
   *  ended, saying meanwhile what is happening; true while it is still
   *  growing. Throws the server's message when the remux failed, and
   *  gives up when nothing has moved for a minute (a wait for a free
   *  slot excepted: that one is shown, and ends). A look that doesn't
   *  reach the server is tried again (`pollOutcome`), so a blip doesn't
   *  end playback before it starts (review 2026-12-13). */
  async function waitForPlaylist(url: string, fromSecs: number): Promise<boolean> {
    let movedAt = Date.now();
    let listed = -1;
    while (!destroyed) {
      let status: number | null = null;
      let text = '';
      let body: { error?: { code?: unknown } } | null = null;
      try {
        const res = await fetch(url, { credentials: 'same-origin', cache: 'no-store' });
        status = res.status;
        if (res.ok) text = await res.text();
        else body = await res.json().catch(() => null);
      } catch {
        // The request, or its answer, never arrived.
        status = null;
      }
      const outcome = pollOutcome(status, body?.error?.code);
      switch (outcome) {
        case 'playlist': {
          if (readyToStart(text, fromSecs)) return !playlistEnded(text);
          const secs = playlistSeconds(text);
          if (secs > listed) {
            listed = secs;
            movedAt = Date.now();
          }
          preparing = preparingLabel('growing', secs, fromSecs);
          break;
        }
        case 'queued':
          movedAt = Date.now();
          preparing = preparingLabel('queued');
          break;
        case 'starting':
          preparing = preparingLabel('starting');
          break;
        case 'unreachable':
          preparing ??= preparingLabel('starting');
          break;
        case 'refused':
          throw new Error(playlistErrorMessage(status ?? 0, body));
      }
      if (Date.now() - movedAt > STUCK_MS) {
        throw new Error(stuckMessage(outcome === 'unreachable'));
      }
      await sleep(2000);
    }
    return false;
  }

  /** T20: while a remux's playlist grows, look again every 10 s, so the
   *  player knows when it has ended and the browser's own measure of
   *  the media's length is whole. Stops with a newer attach. */
  async function watchGrowth(url: string, seq: number) {
    while (growing && !destroyed && seq === attachSeq) {
      await sleep(10_000);
      if (destroyed || seq !== attachSeq) return;
      const text = await fetch(url, { credentials: 'same-origin', cache: 'no-store' })
        .then((res) => (res.ok ? res.text() : ''))
        .catch(() => '');
      if (playlistEnded(text)) growing = false;
    }
  }

  /** T20: playback can't go on. Say why (the first reason given stands),
   *  and take the waiting line, the Skip button and the card down. T24:
   *  `reason`, or else the message, is the error the stopped report
   *  sends with the playback's numbers. */
  function failPlayback(message: string, reason?: string) {
    if (destroyed) return;
    meter.failed(reason ?? message, performance.now());
    preparing = null;
    recovering = null;
    reloadingAt = null;
    playError ??= message;
    offer = null;
    setCard(null);
  }

  function errorText(e: unknown): string {
    return e instanceof Error ? e.message : String(e);
  }

  /** The `<video>`'s own error. One with no source left is the page's
   *  doing (a roll empties the player), and so is an abort. T24: while
   *  hls.js plays the stream it handles the element's errors itself (it
   *  resets the media source, and reports a fatal error only once that
   *  fails), so only a direct-play file or the browser's own HLS gets
   *  here. A network or decode error, once something has played, may
   *  reload; anything else stops playback with its message. */
  function onVideoError() {
    if (!video || destroyed || rolling || !video.currentSrc || hls) return;
    const code = video.error?.code;
    const message = mediaErrorMessage(code);
    if (!message) return;
    const fault = videoFault(code);
    if (fault && positioned) recover(fault, `MediaError ${code}`, message);
    else failPlayback(message, `MediaError ${code}`);
  }

  /** T24 (D65): a fatal error takes the next step of the recovery ladder
   *  (`$lib/recovery`); `reason` is what the stopped report would send,
   *  and `message` what the viewer reads if the ladder gives up. */
  function recover(fault: Fault, reason: string, message: string) {
    if (!video || destroyed || rolling || playError || stoppedByAdmin) return;
    const step = ladder.next(fault, Date.now(), hls !== null);
    if (step === 'give-up') {
      failPlayback(message, reason);
      return;
    }
    meter.recovered();
    // A media reset pauses the video without saying so (it loads the
    // element again), so playback goes on once it can if it was going.
    const wasPlaying = !video.paused;
    switch (step) {
      case 'start-load':
        recovering = 'The connection dropped. Trying again…';
        hls?.startLoad();
        return;
      case 'recover-media':
      case 'swap-audio':
        recovering = 'The video hit a problem. Trying again…';
        readFrames();
        if (step === 'swap-audio') hls?.swapAudioCodec();
        hls?.recoverMediaError();
        if (wasPlaying) resumeWhenReady();
        return;
      case 'reload':
        // A conversion in HEVC that doesn't play after all comes in H.264.
        if (fault === 'media') hevcPlays = false;
        recovering = 'Reloading the stream…';
        void reload(wasPlaying);
        return;
    }
  }

  /** Play again once the reset media can, unless something stopped
   *  playback first or the viewer paused meanwhile. hls.js 1.7.4 does
   *  this too (its interstitials controller plays again when the media
   *  comes back, if it was playing); this is the page's own guarantee. */
  function resumeWhenReady() {
    const media = video;
    const seq = attachSeq;
    const pauses = pauseEvents;
    media?.addEventListener(
      'canplay',
      () => {
        if (!destroyed && seq === attachSeq && pauses === pauseEvents && media.paused && !playError) {
          media.play().catch(() => {});
        }
      },
      { once: true },
    );
  }

  /** T24: the ladder's reload. Ask for the stream again (a fresh token,
   *  and a remux started again if its copy has gone) and go on from the
   *  same position, playing if it was (unless the viewer paused
   *  meanwhile). The bandwidth hls.js measured so far is where the new
   *  estimate starts. */
  async function reload(wasPlaying: boolean, sameSession = false) {
    if (!video || !info) return;
    const pauses = pauseEvents;
    const at = playheadMs();
    reloadingAt = at;
    readFrames();
    const measuredBps = hls && meter.measured() ? hls.bandwidthEstimate : null;
    hls?.destroy();
    hls = null;
    const on = textSubtitles.find((_, i) => video?.textTracks[i]?.mode === 'showing');
    if (on) captions = on.id;
    else if (positioned && !captionsDue) captions = null;
    positioned = false;
    offer = null;
    setCard(null);
    meter.jumped();
    const sentFor = info.item_id;
    // The same part again (D159): the saved place may be a little behind.
    const part = info.part ? { file_id: info.file_id, index: info.part.index } : undefined;
    const p = sameSession
      ? { data: info, error: null }
      : await playbackInfo(sentFor, part);
    // An administrator may have stopped the session meanwhile: its
    // stream stays stopped.
    if (destroyed || rolling || stoppedByAdmin || info?.item_id !== sentFor) return;
    if (!p.data) {
      failPlayback(
        p.error ? asSentence(p.error) : 'The stream could not be loaded again.',
        `reload: ${p.error ?? 'no playback-info'}`,
      );
      return;
    }
    info = p.data;
    try {
      await attach(at > 0 ? at : null, measuredBps);
    } catch (e) {
      failPlayback(errorText(e), `reload: ${errorText(e)}`);
      return;
    }
    if (wasPlaying && pauses === pauseEvents && !destroyed) video?.play().catch(() => {});
  }

  /** Load `info`'s stream into the player. Once its metadata is in, seek
   *  to `startMs` (a resume point or preview time; null for the
   *  beginning), pick the subtitle, and let skips, the card and the
   *  start report go. Throws when the stream can't start; the caller
   *  says why. */
  async function attach(startMs: number | null, startBps: number | null = null) {
    if (!video || !info) return;
    const seq = ++attachSeq;
    growing = false;
    playError = null;
    captionsDue = false;
    for (const track of video.textTracks) track.mode = 'disabled';
    const url = info.stream_url;
    if (info.stream_kind === 'hls') {
      try {
        growing = await waitForPlaylist(url, (startMs ?? 0) / 1000);
      } finally {
        preparing = null;
      }
      if (destroyed || !video || seq !== attachSeq) return;
      if (growing) void watchGrowth(url, seq);
      // hls.js wherever the browser has Media Source Extensions, as the
      // live and radio players do; the browser's own HLS only without
      // them (iPhones before iOS 17.1). Chromium claims native HLS now
      // too (`canPlayType` says "maybe"), but its player can't play a
      // playlist that is still growing (T20: DEMUXER_ERROR_COULD_NOT_PARSE
      // in Chromium 158), so native can't come first.
      if (Hls.isSupported()) {
        // From the beginning, as the playlist itself says: hls.js would
        // start a growing playlist near its end, like a live stream. The
        // seek to `startMs` below goes on from there. T24: the rest of
        // the config (`vodHlsConfig`), and the bandwidth estimate starts
        // where this device last measured on this kind of network.
        const startEstimate =
          startBps ?? startEstimateBps(info.last_bandwidth_kbps, connectionDownlink());
        const config = vodHlsConfig(startEstimate, tv);
        // Asking for segment zero first would restart a resumed encode.
        if (info.transcode_id) config.startPosition = (startMs ?? 0) / 1000;
        const instance = new Hls(
          growing
            ? { ...config, fragLoadPolicy: wholeFilm(Hls.DefaultConfig.fragLoadPolicy) }
            : config,
        );
        hls = instance;
        instance.on(Hls.Events.ERROR, (_event, data) => {
          if (hls !== instance) return;
          const status = data.response?.code;
          // A removed rendition is gone for good. Fetch the reduced
          // master without planning a fresh, full-size transcode.
          if (status === 410 && info?.transcode_id && video && data.response?.url !== lastGone) {
            // A stale master can point back at the same removed URL.
            // Let normal bounded recovery handle a repeat.
            lastGone = data.response?.url;
            void reload(!video.paused, true);
            return;
          }
          if (!outOfTries(data)) return;
          instance.stopLoad();
          recover(
            hlsFault(data.type, data.details, status),
            `${data.type}: ${data.details}${status ? ` (HTTP ${status})` : ''}`,
            hlsErrorMessage(data.type, data.details),
          );
        });
        instance.on(Hls.Events.FRAG_LOADED, (_event, data) => {
          // Back, maybe before what was loaded ran out and playback stopped.
          recovering = null;
          if (data.frag.type === 'main' && data.frag.sn !== 'initSegment') {
            meter.segment(data.frag.stats.loaded, data.frag.duration);
          }
        });
        instance.on(Hls.Events.LEVEL_SWITCHED, (_event, data) => meter.levelSwitched(data.level));
        instance.loadSource(url);
        instance.attachMedia(video);
      } else if (video.canPlayType('application/vnd.apple.mpegurl')) {
        video.src = url;
      } else {
        error = 'This browser cannot play HLS streams.';
        return;
      }
    } else {
      video.src = url;
    }
    video.addEventListener(
      'loadedmetadata',
      () => {
        if (startMs !== null && startMs > 0 && video) {
          ownSeek = true;
          video.currentTime = startMs / 1000;
        }
        // The playhead is where a reload goes on from; reports read it again.
        reloadingAt = null;
        meter.jumped();
        captionsDue = true;
        positioned = true;
        checkPlayhead();
        startReports();
      },
      { once: true },
    );
  }

  /** T5: draw a picture subtitle in, or stop drawing one: the server
   *  plans the stream again, and it goes on from the playhead. */
  function chooseBurn(id: string | null) {
    if (!video || !info || id === info.burned_subtitle_id) return;
    burnChoice = id;
    // It takes the place of the captions.
    if (id) {
      captions = null;
      for (const track of video.textTracks) track.mode = 'disabled';
    }
    void reload(!video.paused);
  }

  function subtitleLabel(s: SubtitleTrackInfo): string {
    const name = s.title ?? s.language ?? 'Subtitle';
    return `${name}${s.is_forced ? ' (forced)' : ''}${s.is_sdh ? ' SDH' : ''}`;
  }

  /** Turn on the captions to start with, once the film plays. Not sooner: a
   *  browser plays nothing until every track that isn't disabled by then has
   *  loaded, and the server can need minutes to read them (D175). */
  function startCaptions() {
    // It played for a moment before it went to the resume point.
    if (!captionsDue || !video || !info || video.readyState < video.HAVE_FUTURE_DATA) return;
    captionsDue = false;
    // The viewer has chosen already.
    if ([...video.textTracks].some((track) => track.mode === 'showing')) return;
    const id = captions === undefined ? info.default_subtitle_id : captions;
    const chosen = textSubtitles.findIndex((s) => s.id === id);
    if (video.textTracks[chosen]) video.textTracks[chosen].mode = 'showing';
  }

  function begin(choice: 'resume' | 'restart') {
    started = true;
    meter.asked(performance.now());
    const startMs = choice === 'resume' && info ? info.resume_position_ms : null;
    attach(startMs)
      .then(() => video?.play().catch(() => {}))
      .catch((e: unknown) => failPlayback(errorText(e)));
  }

  function onPlay() {
    paused = false;
    endReported = false;
    meter.asked(performance.now());
    wake();
    // Playback starting inside a segment counts as reaching it (D22).
    checkPlayhead();
    startReports();
  }
  function onPause() {
    paused = true;
    pauseEvents += 1;
    meter.interrupted(performance.now());
    // The countdown waits while the video is paused (D23).
    checkPlayhead();
    if (!rolling) void report('progress');
  }
  /** T24: the first frame (startup ends) or the end of a stall. */
  function onPlaying() {
    meter.playing(performance.now());
    recovering = null;
    startCaptions();
  }
  /** T28: where the pointer is on the scrub bar, in the film. */
  function scrubTime(e: MouseEvent): number {
    const bar = e.currentTarget as HTMLElement;
    return timeAt(e.clientX - bar.getBoundingClientRect().left, bar.clientWidth, info?.duration_ms ?? 0);
  }
  function scrubTo(ms: number) {
    if (video) video.currentTime = ms / 1000;
  }
  function scrubKey(e: KeyboardEvent) {
    const step = e.key === 'ArrowLeft' ? -10_000 : e.key === 'ArrowRight' ? 10_000 : 0;
    if (!step) return;
    e.preventDefault();
    e.stopPropagation();
    scrubTo(Math.max(0, playMs + step));
  }

  /** T24: waiting for data: a stall, unless it is a seek's own wait. */
  function onWaiting() {
    if (video) meter.waiting(performance.now(), video.seeking);
  }
  /** T24: a seek ends a stall, and its jump isn't playback. The page's
   *  own seek to the starting position leaves a stall going. */
  function onSeeking() {
    if (!ownSeek) meter.interrupted(performance.now());
    meter.jumped();
  }
  function onSeeked() {
    ownSeek = false;
    checkPlayhead();
  }
  /** T24: the media can play again: whatever recovery was under way has
   *  done its part. */
  function onCanPlay() {
    recovering = null;
  }
  /** T24: playback moving on counts towards the meter's played time, and
   *  enough of it ends a spell of trouble for the ladder; the frame counts
   *  are read. Then the playhead's own checks (skips, the card). */
  function onTimeUpdate() {
    if (video) playMs = video.currentTime * 1000;
    if (video && reloadingAt === null) {
      ladder.played(meter.playhead(video.currentTime * 1000, video.seeking));
    }
    readFrames();
    checkPlayhead();
  }
  function onEnded() {
    if (rolling) return;
    if (info?.next_part && previewMs === null && !stoppedByAdmin) {
      void rollToNext(info.next_part);
      return;
    }
    endPlayback();
    // ...and keeps running once it has ended.
    checkPlayhead();
  }
  /** Playback reached the end of the media — by playing there, or by a
   *  skip that ended it (D22): one stopped report per time it gets
   *  there, even when the browser's own `ended` follows a skip. */
  function endPlayback() {
    paused = true;
    if (endReported) return;
    endReported = true;
    void report('stopped');
  }

  function onKey(event: KeyboardEvent) {
    if ((tv && event.key.startsWith('Arrow')) || !video || !isPlayerKey(event)) return;
    // Nothing plays while the page asks where to start.
    if (!started && /^(Space|KeyK|Arrow)/.test(event.code)) return;
    switch (event.code) {
      case 'Space':
      case 'KeyK':
        event.preventDefault();
        // Mid-roll the old episode is done and the next is loading.
        if (rolling) break;
        if (video.paused) void video.play();
        else video.pause();
        break;
      case 'ArrowRight':
        video.currentTime += event.shiftKey ? 30 : 10;
        break;
      case 'ArrowLeft':
        video.currentTime -= event.shiftKey ? 30 : 10;
        break;
      case 'KeyM':
        video.muted = !video.muted;
        break;
      case 'KeyF':
        toggleFullscreen();
        break;
      case 'KeyP':
        if (canPip) togglePip(video);
        break;
    }
  }

  /** The browser's own guess at its link, in Mbit/s (the Network
   *  Information API: Chromium only). */
  function connectionDownlink(): number | null {
    const connection = (navigator as Navigator & { connection?: { downlink?: number } })
      .connection;
    return typeof connection?.downlink === 'number' ? connection.downlink : null;
  }

  /** Playback-info for an item, planned from this browser's own report
   *  of what it plays (T23, D60). Without a report, a GET: the server
   *  plans from its table for browsers. */
  async function playbackInfo(id: string, part?: PartFile) {
    const burn = burnChoice ? `&subtitle=${encodeURIComponent(burnChoice)}` : '';
    // The edition chosen on the film's page (D158), not the next video's.
    const file = part?.file_id ?? (id === itemId ? page.url.searchParams.get('file') : null);
    const edition =
      (file ? `&file_id=${encodeURIComponent(file)}` : '') + (part ? `&part=${part.index}` : '');
    const path = `/api/v1/items/${id}/playback-info?client=web${burn}${edition}`;
    let caps = await deviceCaps();
    if (caps && !hevcPlays) caps = { ...caps, hardware_hevc: false };
    const answer = await (caps
      ? api<PlaybackInfo>(path, { method: 'POST', body: JSON.stringify({ caps }) })
      : api<PlaybackInfo>(path));
    const list = (await playlist)?.data?.items;
    if (list && answer.data) answer.data = inPlaylist(answer.data, list);
    return answer;
  }

  onMount(async () => {
    const [d, p] = await Promise.all([
      api<ItemDetail>(`/api/v1/items/${itemId}`),
      playbackInfo(itemId),
    ]);
    detail = d.data;
    if (p.data) {
      info = p.data;
      skipper = new Skipper(p.data.segments, playerSkipMode(p.data.segment_skip, previewMs !== null));
      // A preview gets no card and no autoplay (D23).
      autoplay = new Autoplay(
        p.data.segments,
        previewMs === null && p.data.autoplay_next && p.data.next_episode !== null,
      );
      try {
        if (previewMs !== null) {
          // Straight to the preview time: no resume prompt.
          started = true;
          meter.asked(performance.now());
          await tick();
          await attach(previewMs);
          video?.play().catch(() => {});
        } else if (p.data.resume_position_ms <= 0) {
          started = true;
          // The <video> only exists once `info` has rendered.
          await tick();
          await attach(null);
        }
      } catch (e) {
        failPlayback(errorText(e));
      }
    } else {
      // The server says what prevented playback.
      error = p.error ? asSentence(p.error) : 'Playback is not available for this item.';
    }
  });

  onDestroy(() => {
    destroyed = true;
    if (progressTimer) clearInterval(progressTimer);
    if (countdownTimer) clearInterval(countdownTimer);
    if (noticeTimer) clearTimeout(noticeTimer);
    if (idleTimer) clearTimeout(idleTimer);
    if (reported) void report('stopped');
    hls?.destroy();
    releaseView(mountPath);
  });
</script>

<svelte:window
  onpagehide={onPageHide}
  onkeydown={onKey}
  onmousedown={keepFocus}
  onpointermove={onActivity}
  onpointerdown={onActivity}
  onfocusin={onActivity}
/>
<svelte:document onfullscreenchange={onFullscreenChange} />

{#if error}
  <p class="error" role="alert">{error}</p>
{:else if !detail || !info}
  <p class="dim">Loading…</p>
{:else}
  <h1>{detail.title}</h1>
  {#if previewMs !== null}
    <p class="preview" role="status">
      <strong>Preview</strong> from {formatSegmentTime(previewMs)} — nothing you watch here is
      saved to watch history.
      <a class="btn small" href={`/item/${detail.id}#segments`}>Back to segments</a>
    </p>
  {/if}
  <p class="dim plan">
    {info.part ? `Part ${info.part.index} of ${info.part.count} · ` : ''}{info.video_sentence ?? planLine(info.action, info.reason)}
    {#each info.warnings as w (w)}<br /><span class="warn">{w}</span>{/each}
  </p>
  {#if info.subtitles.some((s) => s.burnable)}
    <label class="burn">
      Picture subtitles
      <select
        value={info.burned_subtitle_id ?? ''}
        onchange={(e) => chooseBurn(e.currentTarget.value || null)}
      >
        <option value="">Off</option>
        {#each info.subtitles.filter((s) => s.burnable) as sub (sub.id)}
          <option value={sub.id}>{subtitleLabel(sub)}</option>
        {/each}
      </select>
    </label>
  {/if}

  {#if stoppedByAdmin}
    <p class="error" role="alert">
      Playback was stopped by an administrator.
      <button class="btn small" onclick={() => location.reload()}>Play again</button>
    </p>
  {:else if playError}
    <p class="error" role="alert">
      {playError}
      <button class="btn small" onclick={() => location.reload()}>Try again</button>
    </p>
  {/if}

  <div
    class="player-wrap"
    class:idle={idle && !paused}
    class:own-fullscreen={canFullscreen}
    bind:this={wrap}
  >
    <video
      bind:this={video}
      controls
      controlslist={canFullscreen ? 'nofullscreen' : undefined}
      playsinline
      crossorigin="anonymous"
      onplay={onPlay}
      onpause={onPause}
      onended={onEnded}
      onerror={onVideoError}
      onplaying={onPlaying}
      onwaiting={onWaiting}
      onseeking={onSeeking}
      ontimeupdate={onTimeUpdate}
      onseeked={onSeeked}
      oncanplay={onCanPlay}
    >
      {#each textSubtitles as sub (sub.id)}
        <track kind="subtitles" src={sub.url} srclang={sub.language ?? 'und'} label={`${sub.language ?? 'sub'}${sub.is_forced ? ' (forced)' : ''}${sub.is_sdh ? ' SDH' : ''}`} />
      {/each}
    </video>
    {#if !started && info.resume_position_ms > 0}
      <div class="resume" role="dialog" aria-label="Resume playback">
        <p>
          You left off at <strong>{formatDurationMs(info.resume_position_ms)}</strong>
        </p>
        <div class="row">
          <button class="btn primary" onclick={() => begin('resume')}>Resume</button>
          <button class="btn" onclick={() => begin('restart')}>Start over</button>
        </div>
      </div>
    {/if}
    {#if preparing && !rolling}
      <div class="rolling" role="status">
        <p>{preparing}</p>
      </div>
    {/if}
    {#if rolling && rollingTo}
      <div class="rolling" role="status">
        <p>Starting {nextLabel(rollingTo)}…</p>
      </div>
    {:else if rolling && rollingPart}
      <div class="rolling" role="status"><p>Starting part {rollingPart}…</p></div>
    {:else if rollError && rollingPart}
      <div class="rolling" role="alert">
        <p>Part {rollingPart} didn't start: {rollError}</p>
        <div class="row">
          <button
            type="button"
            class="btn"
            onclick={() => info?.next_part && rollToNext(info.next_part)}>Try again</button
          >
          <button type="button" class="btn" onclick={() => (rollError = null)}>Close</button>
        </div>
      </div>
    {:else if rollError && rollingTo}
      <div class="rolling" role="alert">
        <p>{nextLabel(rollingTo)} didn't start: {rollError}</p>
        <div class="row">
          <a class="btn" href={`/item/${rollingTo.id}`}>Open it</a>
          <button type="button" class="btn" onclick={() => (rollError = null)}>Close</button>
        </div>
      </div>
    {/if}
    <div class="skip-layer">
      {#if recovering && !playError}
        <p class="skipped shown" role="status">{recovering}</p>
      {/if}
      <p class="skipped" class:shown={skippedNotice !== null} role="status">
        {skippedNotice ?? ''}
      </p>
      {#if offer}
        <button type="button" class="btn primary skip" onclick={() => offer && skipSegment(offer)}>
          {SKIP_LABELS[offer.kind]}
        </button>
      {/if}
      {#if nextCard !== null && info.next_episode}
        <NextEpisodeCard
          next={info.next_episode}
          remainingMs={nextCard}
          {asking}
          onplaynow={playNextNow}
          oncancel={cancelAutoplay}
        />
      {/if}
    </div>
    {#if canPip || canFullscreen}
      <div class="corner">
        {#if canPip}
          <button
            type="button"
            class="fs"
            onclick={() => video && togglePip(video)}
            aria-label={pip ? 'Leave picture in picture' : 'Picture in picture'}
            aria-pressed={pip}
            title={pip ? 'Leave picture in picture (P)' : 'Picture in picture (P)'}
          >
            <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
              <rect x="3" y="5" width="18" height="14" rx="2" />
              <rect x="12" y="11" width="7" height="6" rx="1" class="fill" />
            </svg>
          </button>
        {/if}
        {#if canFullscreen}
          <button
            type="button"
            class="fs"
            onclick={toggleFullscreen}
            aria-label={fullscreen ? 'Leave full screen' : 'Full screen'}
            title={fullscreen ? 'Leave full screen (F)' : 'Full screen (F)'}
          >
            <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
              {#if fullscreen}
                <path d="M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5" />
              {:else}
                <path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />
              {/if}
            </svg>
          </button>
        {/if}
      </div>
    {/if}
  </div>

  {#if info.trickplay && (info.duration_ms ?? 0) > 0}
    {@const tp = info.trickplay}
    {@const lengthMs = info.duration_ms ?? 1}
    <div
      class="scrub"
      role="slider"
      tabindex="0"
      aria-label="Seek"
      aria-valuemin={0}
      aria-valuemax={Math.round(lengthMs / 1000)}
      aria-valuenow={Math.round(playMs / 1000)}
      aria-valuetext={formatDurationMs(playMs)}
      bind:clientWidth={scrubWidth}
      onpointermove={(e) => (hoverMs = scrubTime(e))}
      onpointerleave={() => (hoverMs = null)}
      onclick={(e) => scrubTo(scrubTime(e))}
      onkeydown={scrubKey}
    >
      <div class="track">
        <div class="played" style:width={`${Math.min(100, (playMs / lengthMs) * 100)}%`}></div>
      </div>
      {#if hoverMs !== null}
        {@const tile = tileAt(tp, hoverMs)}
        {@const left = Math.max(0, Math.min(scrubWidth - tp.width / 2, (hoverMs / lengthMs) * scrubWidth - tp.width / 4))}
        <div class="thumb" style:left={`${left}px`} aria-hidden="true">
          <div
            class="frame"
            style:width={`${tp.width / 2}px`}
            style:height={`${tp.height / 2}px`}
            style:background-image={`url(${tile.url})`}
            style:background-size={`${(tp.columns * tp.width) / 2}px ${(tp.rows * tp.height) / 2}px`}
            style:background-position={`-${tile.x / 2}px -${tile.y / 2}px`}
          ></div>
          <span>{formatDurationMs(hoverMs)}</span>
        </div>
      {/if}
    </div>
  {/if}

  {#if info.audio_streams.length > 1}
    <p class="dim">
      Audio tracks: {info.audio_streams.map((a) => `${a.language ?? '?'} (${a.codec ?? '?'})`).join(' · ')}
      — the browser plays the default track for direct play.
    </p>
  {/if}

  <p class="dim keys">
    Keys: space play/pause · ←/→ seek 10s (shift 30s) · F fullscreen · M mute{canPip
      ? ' · P picture in picture'
      : ''}
  </p>
  <p><a class="btn" href={`/item/${detail.kind === 'extra' ? detail.series_id : detail.id}`}>← Back to details</a></p>
{/if}

<style>
  .scrub {
    position: relative;
    padding: 10px 0;
    margin-top: 6px;
    cursor: pointer;
    touch-action: none;
  }
  .scrub:focus-visible {
    outline: 2px solid var(--accent, #6aa0ff);
    outline-offset: 2px;
  }
  .scrub .track {
    height: 6px;
    border-radius: 3px;
    background: var(--border, #333);
    overflow: hidden;
  }
  .scrub .played {
    height: 100%;
    background: var(--accent, #6aa0ff);
  }
  .scrub .thumb {
    position: absolute;
    bottom: 110px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    pointer-events: none;
    z-index: 2;
  }
  .scrub .frame {
    border: 2px solid #fff;
    border-radius: 4px;
    background-repeat: no-repeat;
    background-color: #000;
    box-shadow: 0 2px 8px rgb(0 0 0 / 0.5);
  }
  .scrub .thumb span {
    font-size: 0.8rem;
    background: rgb(0 0 0 / 0.75);
    color: #fff;
    padding: 1px 6px;
    border-radius: 3px;
  }
  .player-wrap {
    position: relative;
    background: #000;
    border-radius: var(--radius);
    overflow: hidden;
  }
  .player-wrap:fullscreen {
    border-radius: 0;
    display: flex;
    align-items: center;
  }
  .player-wrap.idle:fullscreen {
    cursor: none;
  }
  video {
    width: 100%;
    max-height: 78vh;
    display: block;
  }
  .player-wrap:fullscreen video {
    height: 100%;
    max-height: none;
  }
  /* Chromium's own full-screen button (greyed out by `controlslist`). */
  .player-wrap.own-fullscreen video::-webkit-media-controls-fullscreen-button {
    display: none;
  }
  /* Above the browser's control bar, so neither covers the other. It
     spans the player, so the next-episode card can size itself to it;
     what it holds sits at the right. */
  .skip-layer {
    position: absolute;
    left: 1.25rem;
    right: 1.25rem;
    bottom: 4.5rem;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 0.5rem;
    pointer-events: none;
  }
  .skip-layer > * {
    pointer-events: auto;
  }
  .skip {
    font-size: 1.05rem;
    padding: 0.65rem 1.3rem;
    box-shadow: 0 0.3rem 1.2rem rgba(0, 0, 0, 0.55);
  }
  .skipped {
    margin: 0;
    opacity: 0;
    transition: opacity 0.25s;
  }
  .skipped.shown {
    opacity: 1;
    background: rgba(11, 14, 20, 0.86);
    border: 1px solid var(--line);
    border-radius: 0.6rem;
    padding: 0.45rem 0.9rem;
  }
  .corner {
    position: absolute;
    top: 0.75rem;
    right: 0.75rem;
    display: flex;
    gap: 0.5rem;
  }
  .fs {
    display: grid;
    place-items: center;
    width: 2.6rem;
    height: 2.6rem;
    padding: 0;
    color: #fff;
    background: rgba(11, 14, 20, 0.6);
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: 0.6rem;
    cursor: pointer;
    transition: opacity 0.3s;
  }
  .fs:hover {
    border-color: var(--accent);
  }
  .fs svg {
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .fs svg .fill {
    fill: currentColor;
    stroke: none;
  }
  .player-wrap.idle .fs:not(:focus-visible) {
    opacity: 0;
    pointer-events: none;
  }
  .resume,
  .rolling {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    align-content: center;
    gap: 0.8rem;
    background: rgba(0, 0, 0, 0.72);
    text-align: center;
  }
  .rolling {
    padding: 1rem;
  }
  .rolling p {
    margin: 0;
  }
  .row {
    display: flex;
    gap: 0.7rem;
    justify-content: center;
  }
  .burn {
    display: inline-flex;
    gap: 0.5rem;
    align-items: center;
    margin: 0 0 0.75rem;
    font-size: 0.9rem;
  }
  .burn select {
    background: var(--bg-raise);
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    padding: 0.35rem 0.6rem;
  }
  .warn {
    color: var(--accent);
  }
  .preview {
    display: flex;
    gap: 0.6rem;
    align-items: center;
    flex-wrap: wrap;
    border: 1px solid var(--accent);
    border-radius: 0.6rem;
    padding: 0.5rem 0.8rem;
  }
  .keys {
    font-size: 0.85rem;
  }
</style>
