<script lang="ts">
  import { tv } from '$lib/tv';
  import { canPip, togglePip } from '$lib/pip';
  import { TV_BUFFER } from '$lib/recovery';
  // The live player (LTV7): a channel, played from LTV6's live HLS.
  //
  // Live mode (`$lib/liveMode`) is the item player with everything an
  // item has and a channel hasn't taken away: no resume prompt, no Skip
  // button, no next-episode card or autoplay, no "Still watching?", and
  // no position kept (the server writes no watch state for a channel).
  // The browser's own controls are off, since their seek bar runs over
  // whatever the browser holds; this page's controls hold seeking to the
  // live window the server keeps (24 seconds): pause, rewind into it, and
  // "Go live" back to the edge.
  //
  // What it has instead: channel up / down (the buttons, Page Up / Page
  // Down, or a remote's channel keys) in the library's channel order,
  // wrapping round; and a now/next overlay (on each tune, on "Info" or
  // I) with the programme on now, how far through it is, and what comes
  // next. A channel switch happens in this same page, so full screen
  // stays, and the URL follows it in place of this history entry.
  //
  // Sessions ride LTV6's reports with `channel_id`: a start report once
  // it plays, then one every 10 s to keep it in Now Playing (their
  // position is ignored), and a stopped report on leaving, also by
  // closing the tab, so that the tuner is free (R25-52). An admin's
  // stop answers the next report 409 (and when the stream fails first,
  // a report is sent before anything else). A channel that stops (its
  // run ended: the HLS goes 404) is asked for once more, which starts it
  // again; after that the page says so and offers to try again.
  import { onDestroy, onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import Hls from 'hls.js';
  import { api, apiOnceBack } from '$lib/api';
  import {
    OVERLAY_MS,
    atLive,
    behindLabel,
    channelKey,
    clampToWindow,
    liveEdge,
    liveWindow,
    programmeProgress,
    type LiveWindow,
  } from '$lib/liveMode';
  import { carryView, releaseView } from '$lib/viewKey.svelte';
  import {
    channelLabel,
    clockTime,
    deviceLabel,
    timeRange,
    type LiveChannelDetail,
    type LivePlaybackInfo,
  } from '$lib/types';

  const mountPath = page.url.pathname;
  /** The segment length LTV6 writes. */
  const SEGMENT_SECS = 4;

  let channelId = $state(page.params.id ?? '');
  let channel = $state<LiveChannelDetail | null>(null);
  let info = $state<LivePlaybackInfo | null>(null);
  /** Why the channel isn't playing (the server's words), or null. */
  let problem = $state<string | null>(null);
  /** The channel itself isn't there for this profile (404). */
  let missing = $state(false);
  let tuning = $state(false);
  /** The channel being tuned to, by number and name, while its own
   *  detail loads. */
  let tuningLabel = $state<string | null>(null);
  /** Channel presses made before the new channel's neighbours were
   *  known: +1 per up, −1 per down, taken one at a time. */
  let pendingSteps = 0;
  /** The overlay goes up again when the tuned channel's picture starts. */
  let overlayOnPlay = false;
  let video = $state<HTMLVideoElement | null>(null);
  let wrap = $state<HTMLDivElement | null>(null);
  let hls: Hls | null = null;
  let destroyed = false;
  /** Bumped on each tune: answers for an earlier one are dropped. */
  let generation = 0;

  let sessionId: string | null = null;
  let reported = false;
  let progressTimer: ReturnType<typeof setInterval> | null = null;
  let stoppedByAdmin = $state(false);
  /** When the channel was last asked for again after it stopped. */
  let lastRestart = 0;

  let paused = $state(true);
  let blocked = $state(false);
  let muted = $state(false);
  let volume = $state(1);
  let window_ = $state<LiveWindow | null>(null);
  let current = $state(0);
  let overlay = $state(true);
  let overlayTimer: ReturnType<typeof setTimeout> | null = null;
  let nowMs = $state(Date.now());
  let clockTimer: ReturnType<typeof setInterval> | null = null;
  let guideTimer: ReturnType<typeof setTimeout> | null = null;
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
  let idle = $state(false);
  let idleTimer: ReturnType<typeof setTimeout> | null = null;

  const live = $derived(atLive(current, window_, SEGMENT_SECS));
  /** "Live · copied as it is · h264 360p · aac". */
  const planLine = $derived.by(() => {
    if (!info) return '';
    const parts = [info.converted ? 'Live · converted by the server' : 'Live · copied as it is'];
    if (info.video?.codec) {
      parts.push(info.video.height ? `${info.video.codec} ${info.video.height}p` : info.video.codec);
    }
    if (info.audio?.codec) parts.push(info.audio.codec);
    parts.push(`you can pause or go back up to ${info.window_secs} seconds`);
    return parts.join(' · ');
  });

  // ------------------------------------------------------------ reports

  /** A session report for the channel playing now. Never rejects. */
  function report(kind: 'start' | 'progress' | 'stopped'): Promise<void> {
    if (!info || stoppedByAdmin) return Promise.resolve();
    if (kind !== 'start' && !reported) return Promise.resolve();
    const sentFor = info.channel_id;
    const body: Record<string, unknown> = { channel_id: sentFor, position_ms: 0 };
    if (kind === 'start') {
      reported = true;
      body.client_name = 'Parlour Web';
      body.device_name = deviceLabel(navigator.userAgent);
    } else if (sessionId) {
      body.session_id = sessionId;
    }
    return api<{ session_id: string }>(`/api/v1/playback/${kind}`, {
      method: 'POST',
      body: JSON.stringify(body),
      keepalive: kind === 'stopped',
    }).then(({ status, data }) => {
      if (info?.channel_id !== sentFor) return;
      if (kind === 'start' && data) sessionId = data.session_id;
      if (kind === 'progress' && status === 409) onStoppedByAdmin();
    });
  }

  function stopReports() {
    if (progressTimer) clearInterval(progressTimer);
    progressTimer = null;
    if (reported) void report('stopped');
    reported = false;
    sessionId = null;
  }

  function onStoppedByAdmin() {
    stoppedByAdmin = true;
    if (progressTimer) clearInterval(progressTimer);
    progressTimer = null;
    detach();
  }

  // ------------------------------------------------------------ the stream

  function detach() {
    hls?.destroy();
    hls = null;
    if (video) {
      video.pause();
      video.removeAttribute('src');
      video.load();
    }
    window_ = null;
    current = 0;
  }

  /** Play `info`'s live playlist: hls.js where the browser has Media
   *  Source (LTV6 reading 7: TS segments), else the browser's own HLS. */
  function attach(p: LivePlaybackInfo) {
    if (!video) return;
    if (Hls.isSupported()) {
      hls = new Hls({
        liveSyncDurationCount: 2,
        liveDurationInfinity: true,
        backBufferLength: p.window_secs,
        ...(tv ? TV_BUFFER : {}),
      });
      hls.on(Hls.Events.ERROR, (_e, data) => {
        if (data.fatal) void streamLost();
      });
      hls.loadSource(p.stream_url);
      hls.attachMedia(video);
    } else if (video.canPlayType('application/vnd.apple.mpegurl')) {
      video.src = p.stream_url;
    } else {
      problem = 'This browser cannot play HLS streams.';
      return;
    }
    void play();
  }

  async function play() {
    if (!video) return;
    try {
      await video.play();
      blocked = false;
    } catch {
      // The browser wants a press first (a reload, or a fresh tab).
      blocked = true;
    }
  }

  /** The playback-info answer, as a stream or a reason. */
  async function ask(id: string): Promise<LivePlaybackInfo | string> {
    const gen = generation;
    const { status, data, error } = await apiOnceBack<LivePlaybackInfo>(
      `/api/v1/livetv/channels/${id}/playback-info?client=web`,
      () => gen === generation && !destroyed,
    );
    if (data) return data;
    if (status === 422) return `This channel can't play in your browser. ${error ?? ''}`.trim();
    if (status === 404) return 'This channel isn’t available.';
    return error ?? 'The channel could not be started.';
  }

  /** The stream went away: the run ended (a stall, or the provider
   *  stopped), or the network failed. Ask once more, which starts the
   *  channel again; not more than once a minute. */
  async function streamLost() {
    if (destroyed || stoppedByAdmin || !info) return;
    const gen = generation;
    // An admin's stop cuts the stream as well (its token is revoked):
    // the session's own report says so (409) before anything restarts.
    if (reported) {
      await report('progress');
      if (stoppedByAdmin || gen !== generation || destroyed) return;
    }
    stopReports();
    detach();
    if (Date.now() - lastRestart < 60_000) {
      problem = 'The channel stopped playing.';
      return;
    }
    lastRestart = Date.now();
    tuning = true;
    const got = await ask(channelId);
    if (gen !== generation || destroyed) return;
    tuning = false;
    if (typeof got === 'string') {
      problem = got;
      return;
    }
    info = got;
    attach(got);
  }

  // ------------------------------------------------------------ channels

  /** Load the channel's detail (now/next, up/down). */
  async function loadDetail(id: string, gen: number) {
    const { status, data } = await apiOnceBack<LiveChannelDetail>(
      `/api/v1/livetv/channels/${id}`,
      () => gen === generation && !destroyed,
    );
    if (gen !== generation) return;
    if (status === 404) missing = true;
    if (data && data.id === channelId) {
      channel = data;
      scheduleGuide();
    }
  }

  /** Reload now/next when the programme on now ends. */
  function scheduleGuide() {
    if (guideTimer) clearTimeout(guideTimer);
    guideTimer = null;
    const ends = channel?.now?.ends_at ?? channel?.next?.starts_at;
    if (!ends) return;
    const wait = Math.max(5_000, Date.parse(ends) - Date.now() + 2_000);
    if (wait > 6 * 3600_000) return;
    const gen = generation;
    guideTimer = setTimeout(() => void loadDetail(channelId, gen), wait);
  }

  /** Tune to a channel: stop the one playing (its stopped report goes
   *  out), load the new one's detail, then start it in the same player.
   *  Presses made meanwhile step on from it once its neighbours are
   *  known, without starting the channels passed over. */
  async function tune(id: string, moveUrl: boolean, label: string | null = null) {
    const gen = ++generation;
    stopReports();
    detach();
    problem = null;
    missing = false;
    stoppedByAdmin = false;
    lastRestart = 0;
    tuning = true;
    tuningLabel = label;
    channelId = id;
    if (moveUrl) {
      const path = `/watch/live/${id}`;
      carryView(mountPath, path);
      void goto(path, { replaceState: true, noScroll: true, keepFocus: true });
    }
    await loadDetail(id, gen);
    if (gen !== generation || destroyed) return;
    if (pendingSteps !== 0 && channel?.id === id) {
      const dir = pendingSteps > 0 ? 'up' : 'down';
      pendingSteps -= Math.sign(pendingSteps);
      const to = dir === 'up' ? channel.up : channel.down;
      if (to) {
        void tune(to.id, true, channelLabel(to));
        return;
      }
      pendingSteps = 0;
    }
    showOverlay();
    overlayOnPlay = true;
    const got = await ask(id);
    if (gen !== generation || destroyed) return;
    tuning = false;
    tuningLabel = null;
    if (typeof got === 'string') {
      info = null;
      problem = got;
      return;
    }
    info = got;
    attach(got);
  }

  function channelStep(dir: 'up' | 'down') {
    // The new channel's neighbours aren't known yet: step on once they are.
    if (channel?.id !== channelId) {
      if (tuning) pendingSteps += dir === 'up' ? 1 : -1;
      return;
    }
    const to = dir === 'up' ? channel?.up : channel?.down;
    if (to) void tune(to.id, true, channelLabel(to));
  }

  // ------------------------------------------------------------ controls

  function syncWindow() {
    if (!video) return;
    window_ = liveWindow(video.seekable);
    current = video.currentTime;
  }

  /** A seek, held to the live window. */
  function seekTo(target: number) {
    if (!video) return;
    syncWindow();
    video.currentTime = clampToWindow(target, video.currentTime, window_);
    current = video.currentTime;
  }

  function goLive() {
    syncWindow();
    if (window_) seekTo(liveEdge(window_, SEGMENT_SECS));
    if (video?.paused) void play();
  }

  /** The browser (or hls.js) moved the playhead outside the window:
   *  bring it back in. */
  function onSeeking() {
    if (!video) return;
    syncWindow();
    const held = clampToWindow(video.currentTime, video.currentTime, window_);
    if (Math.abs(held - video.currentTime) > 0.5) video.currentTime = held;
  }

  function togglePlay() {
    if (!video) return;
    if (video.paused) void play();
    else video.pause();
  }

  function toggleMute() {
    if (video) video.muted = !video.muted;
  }

  function showOverlay() {
    overlay = true;
    if (overlayTimer) clearTimeout(overlayTimer);
    overlayTimer = setTimeout(() => (overlay = false), OVERLAY_MS);
  }

  function toggleOverlay() {
    if (overlay) {
      overlay = false;
      if (overlayTimer) clearTimeout(overlayTimer);
    } else {
      showOverlay();
    }
  }

  function toggleFullscreen() {
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    else if (canFullscreen && wrap) void wrap.requestFullscreen().catch(() => {});
  }

  function wake() {
    idle = false;
    if (idleTimer) clearTimeout(idleTimer);
    idleTimer = setTimeout(() => (idle = true), 3000);
  }

  function onActivity(event: Event) {
    if (!wrap || !(event.target instanceof Node) || !wrap.contains(event.target)) return;
    wake();
  }

  function onKey(event: KeyboardEvent) {
    if (tv && event.key.startsWith('Arrow')) return;
    const target = event.target;
    if (
      target instanceof HTMLElement &&
      (target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName)) &&
      !(target instanceof HTMLInputElement && target.type === 'range')
    ) {
      return;
    }
    const step = channelKey(event.key);
    if (step) {
      event.preventDefault();
      channelStep(step);
      return;
    }
    if (!video) return;
    switch (event.code) {
      case 'Space':
      case 'KeyK':
        event.preventDefault();
        togglePlay();
        break;
      case 'ArrowLeft':
        event.preventDefault();
        seekTo(video.currentTime - (event.shiftKey ? 10 : 5));
        break;
      case 'ArrowRight':
        event.preventDefault();
        seekTo(video.currentTime + (event.shiftKey ? 10 : 5));
        break;
      case 'KeyL':
        goLive();
        break;
      case 'KeyI':
        toggleOverlay();
        break;
      case 'KeyM':
        toggleMute();
        break;
      case 'KeyF':
        toggleFullscreen();
        break;
      case 'KeyP':
        if (canPip) togglePip(video);
        break;
    }
  }

  function onPlaying() {
    paused = false;
    blocked = false;
    wake();
    if (overlayOnPlay) {
      overlayOnPlay = false;
      showOverlay();
    }
    if (!reported) void report('start');
    if (!progressTimer) progressTimer = setInterval(() => void report('progress'), 10_000);
  }

  onMount(() => {
    clockTimer = setInterval(() => {
      nowMs = Date.now();
      syncWindow();
    }, 1000);
    void tune(channelId, false);
  });

  onDestroy(() => {
    destroyed = true;
    generation++;
    stopReports();
    hls?.destroy();
    for (const t of [overlayTimer, guideTimer, idleTimer]) if (t) clearTimeout(t);
    if (clockTimer) clearInterval(clockTimer);
    releaseView(mountPath);
  });
</script>

<svelte:window
  onpagehide={stopReports}
  onkeydown={onKey}
  onpointermove={onActivity}
  onpointerdown={onActivity}
  onfocusin={onActivity}
/>
<svelte:document
  onfullscreenchange={() => (fullscreen = wrap !== null && document.fullscreenElement === wrap)}
/>

<svelte:head>
  <title>{channel ? channelLabel(channel) : 'Live TV'} · Parlour</title>
</svelte:head>

{#if missing}
  <p class="error" role="alert">This channel isn’t available.</p>
  <p><a class="btn" href="/livetv">← Channels</a></p>
{:else}
  <div class="title-row">
    {#if channel?.logo_url}<img class="logo" src={channel.logo_url} alt="" />{/if}
    <h1>
      {channel?.id === channelId ? channelLabel(channel) : (tuningLabel ?? (channel ? channelLabel(channel) : 'Live TV'))}
    </h1>
    {#if info && !problem}<span class="badge" class:behind={!live || paused}>LIVE</span>{/if}
    {#if channel?.hidden}<span class="chip">Hidden</span>{/if}
  </div>
  {#if info}
    <p class="dim plan">{planLine}</p>
  {/if}

  {#if stoppedByAdmin}
    <p class="error" role="alert">
      Playback was stopped by an administrator.
      <button class="btn small" onclick={() => void tune(channelId, false)}>Play again</button>
    </p>
  {/if}

  <div
    class="player-wrap"
    class:idle={idle && !paused}
    bind:this={wrap}
    role="region"
    aria-label="Live player"
  >
    <!-- svelte-ignore a11y_media_has_caption -->
    <video
      bind:this={video}
      bind:muted
      bind:volume
      playsinline
      onplaying={onPlaying}
      onpause={() => (paused = true)}
      onplay={() => (paused = false)}
      onseeking={onSeeking}
      ontimeupdate={syncWindow}
      onerror={() => {
        if (!hls) void streamLost();
      }}
    ></video>

    {#if tuning}
      <div class="veil" role="status"><p>
          Tuning to {tuningLabel ?? (channel?.id === channelId ? channelLabel(channel) : 'the channel')}…
        </p></div>
    {:else if problem}
      <div class="veil" role="alert">
        <p>{problem}</p>
        <div class="row">
          <button type="button" class="btn" onclick={() => void tune(channelId, false)}>Try again</button>
          {#if channel?.up}
            <button type="button" class="btn" onclick={() => channelStep('up')}>
              Next channel: {channelLabel(channel.up)}
            </button>
          {/if}
        </div>
      </div>
    {:else if blocked}
      <div class="veil">
        <button type="button" class="btn primary big" onclick={() => void play()}>▶ Play</button>
      </div>
    {/if}

    {#if overlay && channel && !problem && !stoppedByAdmin}
      <div class="overlay" role="status" aria-label="Now and next">
        <div class="ov-head">
          {#if channel.logo_url}<img src={channel.logo_url} alt="" />{/if}
          <strong>{channelLabel(channel)}</strong>
        </div>
        {#if channel.now}
          <p class="ov-now">
            <span class="dim">Now · {timeRange(channel.now)}</span><br />
            <span class="ov-title">{channel.now.title}</span>
            {#if channel.now.subtitle}<span class="dim"> — {channel.now.subtitle}</span>{/if}
          </p>
          <span class="ov-bar"
            ><span
              style={`width: ${programmeProgress(channel.now.starts_at, channel.now.ends_at, nowMs) * 100}%`}
            ></span></span
          >
        {:else}
          <p class="dim">{channel.has_guide ? 'Nothing listed now.' : 'No guide information for this channel.'}</p>
        {/if}
        {#if channel.next}
          <p class="ov-next">
            <span class="dim">Next · {clockTime(channel.next.starts_at)}</span>
            {channel.next.title}
          </p>
        {/if}
      </div>
    {/if}

    <div class="controls" role="group" aria-label="Player controls">
      <button
        type="button"
        class="ctl"
        onclick={togglePlay}
        aria-label={paused ? 'Play' : 'Pause'}
        title={paused ? 'Play (space)' : 'Pause (space)'}>{paused ? '▶' : '❚❚'}</button
      >
      <button
        type="button"
        class="ctl"
        onclick={() => channelStep('down')}
        disabled={!channel?.down}
        aria-label={channel?.down ? `Channel down: ${channelLabel(channel.down)}` : 'Channel down'}
        title="Channel down (Page Down)">CH −</button
      >
      <button
        type="button"
        class="ctl"
        onclick={() => channelStep('up')}
        disabled={!channel?.up}
        aria-label={channel?.up ? `Channel up: ${channelLabel(channel.up)}` : 'Channel up'}
        title="Channel up (Page Up)">CH +</button
      >
      <label class="window" title="The live window: pause or go back up to its start">
        <span class="sr-only">Position in the live window</span>
        <input
          type="range"
          min={window_?.start ?? 0}
          max={window_?.end ?? 0}
          step="0.5"
          value={current}
          disabled={!window_}
          oninput={(e) => seekTo(Number((e.currentTarget as HTMLInputElement).value))}
        />
      </label>
      <button
        type="button"
        class="ctl live-btn"
        class:at-live={live}
        onclick={goLive}
        aria-label={live ? 'At live' : 'Go live'}
        title="Go live (L)">{behindLabel(current, window_, SEGMENT_SECS)}</button
      >
      <button type="button" class="ctl" onclick={toggleOverlay} aria-pressed={overlay} title="Now and next (I)"
        >Info</button
      >
      <button
        type="button"
        class="ctl"
        onclick={toggleMute}
        aria-label={muted ? 'Unmute' : 'Mute'}
        title="Mute (M)">{muted ? '🔇' : '🔊'}</button
      >
      <label class="vol">
        <span class="sr-only">Volume</span>
        <input type="range" min="0" max="1" step="0.05" bind:value={volume} />
      </label>
      {#if canPip}
        <button
          type="button"
          class="ctl"
          onclick={() => video && togglePip(video)}
          aria-label={pip ? 'Leave picture in picture' : 'Picture in picture'}
          aria-pressed={pip}
          title={pip ? 'Leave picture in picture (P)' : 'Picture in picture (P)'}>⧉</button
        >
      {/if}
      {#if canFullscreen}
        <button
          type="button"
          class="ctl"
          onclick={toggleFullscreen}
          aria-label={fullscreen ? 'Leave full screen' : 'Full screen'}
          title={fullscreen ? 'Leave full screen (F)' : 'Full screen (F)'}>⛶</button
        >
      {/if}
    </div>
  </div>

  <p class="dim keys">
    Keys: space play/pause · ←/→ back/forward 5s in the live window · L go live · Page Up/Down change
    channel · I now and next · F full screen · M mute{canPip ? ' · P picture in picture' : ''}
  </p>
  <p>
    <a class="btn" href={channel ? `/livetv?library=${channel.library_id}` : '/livetv'}>← Channels</a>
    <a class="btn" href={channel ? `/livetv/guide?library=${channel.library_id}` : '/livetv/guide'}
      >Guide</a
    >
  </p>
{/if}

<style>
  .title-row {
    display: flex;
    align-items: center;
    gap: 0.7rem;
  }
  .title-row h1 {
    margin: 0.4rem 0;
  }
  .logo {
    height: 2.2rem;
    max-width: 4rem;
    object-fit: contain;
  }
  .badge {
    background: var(--danger);
    color: #fff;
    font-weight: 700;
    font-size: 0.75rem;
    border-radius: 0.3rem;
    padding: 0.1rem 0.4rem;
  }
  .badge.behind {
    background: var(--line);
    color: var(--text-dim);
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
    max-height: 72vh;
    min-height: 14rem;
    display: block;
  }
  .player-wrap:fullscreen video {
    height: 100%;
    max-height: none;
  }
  .veil {
    position: absolute;
    inset: 0 0 3.2rem;
    display: grid;
    place-items: center;
    align-content: center;
    gap: 0.8rem;
    padding: 1rem;
    background: rgba(0, 0, 0, 0.72);
    text-align: center;
  }
  .veil p {
    margin: 0;
    max-width: 40rem;
  }
  .big {
    font-size: 1.2rem;
    padding: 0.8rem 1.6rem;
  }
  .row {
    display: flex;
    gap: 0.7rem;
    justify-content: center;
    flex-wrap: wrap;
  }
  .overlay {
    position: absolute;
    left: 1rem;
    top: 1rem;
    max-width: min(30rem, calc(100% - 2rem));
    background: rgba(11, 14, 20, 0.86);
    border: 1px solid var(--line);
    border-radius: 0.7rem;
    padding: 0.7rem 0.9rem;
  }
  .overlay p {
    margin: 0.35rem 0;
  }
  .ov-head {
    display: flex;
    align-items: center;
    gap: 0.6rem;
  }
  .ov-head img {
    height: 1.8rem;
    max-width: 3rem;
    object-fit: contain;
  }
  .ov-title {
    font-size: 1.1rem;
    font-weight: 600;
  }
  .ov-bar {
    display: block;
    height: 3px;
    background: var(--line);
    border-radius: 2px;
    overflow: hidden;
  }
  .ov-bar span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  .controls {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    display: flex;
    align-items: center;
    gap: 0.4rem;
    padding: 0.5rem 0.6rem;
    background: linear-gradient(transparent, rgba(0, 0, 0, 0.85));
    transition: opacity 0.3s;
  }
  .player-wrap.idle .controls:not(:focus-within) {
    opacity: 0;
  }
  .ctl {
    background: rgba(11, 14, 20, 0.6);
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: 0.5rem;
    color: #fff;
    padding: 0.3rem 0.6rem;
    min-width: 2.4rem;
    cursor: pointer;
    white-space: nowrap;
  }
  .ctl:hover:not(:disabled) {
    border-color: var(--accent);
  }
  .ctl:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .window {
    flex: 1;
    display: flex;
  }
  .window input {
    width: 100%;
  }
  .vol input {
    width: 5rem;
  }
  .live-btn {
    font-variant-numeric: tabular-nums;
    min-width: 4.2rem;
  }
  .live-btn.at-live {
    background: var(--danger);
    border-color: var(--danger);
    font-weight: 700;
  }
  /* On a phone they go under the picture, in as many rows as they need. */
  @media (max-width: 640px) {
    .player-wrap:not(:fullscreen) {
      display: grid;
    }
    .player-wrap:not(:fullscreen) > :is(video, .veil) {
      grid-area: 1 / 1;
    }
    .player-wrap:not(:fullscreen) > .veil {
      position: relative;
      inset: auto;
    }
    .player-wrap:not(:fullscreen) > .controls {
      position: static;
      opacity: 1 !important;
    }
    .controls {
      flex-wrap: wrap;
    }
    .window {
      order: -1;
      flex: 1 0 100%;
    }
  }
  .keys {
    font-size: 0.85rem;
  }
  .plan {
    margin: 0 0 0.6rem;
  }
</style>
