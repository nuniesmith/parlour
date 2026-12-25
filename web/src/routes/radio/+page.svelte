<script lang="ts">
  import { tv } from '$lib/tv';
  import { TV_BUFFER } from '$lib/recovery';
  // Radio → Stations (LTV10): the stations this profile may hear, in
  // channel order — its starred ones first, then every station — each
  // with what it is playing now while someone listens (its stream's ICY
  // title). A station has no picture, so it plays here, in a player bar,
  // not on a player page: an <audio> element, hls.js first (LTV7 reading
  // 9), LTV6's playback-info and reports with `channel_id` (start once
  // it plays, progress every 10 s, stopped on a switch or on leaving).
  // A station that stops is asked for once more (at most once a
  // minute), then the bar offers "Try again". ★ is this profile's own.
  // `?library=` picks the radio library when the profile has several.
  // Logos come from Parlour's cache only.
  import { onDestroy, tick } from 'svelte';
  import { page } from '$app/state';
  import Hls from 'hls.js';
  import { api } from '$lib/api';
  import {
    NOW_PLAYING_POLL_MS,
    PROGRESS_MS,
    mayRestart,
    nowPlayingText,
    refusalText,
    stationGroups,
    stationSections,
  } from '$lib/radio';
  import { session } from '$lib/session.svelte';
  import {
    deviceLabel,
    type LivePlaybackInfo,
    type RadioNowPlaying,
    type RadioStation,
  } from '$lib/types';

  const libraries = $derived(session.libraries.filter((l) => l.kind === 'radio'));
  const libraryId = $derived(page.url.searchParams.get('library') ?? libraries[0]?.id ?? null);
  const library = $derived(libraries.find((l) => l.id === libraryId) ?? null);

  let stations = $state<RadioStation[] | null>(null);
  let error = $state<string | null>(null);
  let group = $state('');

  const groups = $derived(stationGroups(stations ?? []));
  const sections = $derived(stationSections(stations ?? [], group));

  // The player bar.
  let audio = $state<HTMLAudioElement | null>(null);
  let playing = $state<RadioStation | null>(null);
  let info = $state<LivePlaybackInfo | null>(null);
  let tuning = $state(false);
  let paused = $state(true);
  let problem = $state<string | null>(null);
  let stoppedByAdmin = $state(false);
  let nowPlaying = $state<string | null>(null);
  let volume = $state(1);
  let muted = $state(false);
  let hls: Hls | null = null;
  let reported = false;
  let sessionId: string | null = null;
  let progressTimer: ReturnType<typeof setInterval> | null = null;
  let titleTimer: ReturnType<typeof setInterval> | null = null;
  let lastRestart = 0;
  let generation = 0;
  let destroyed = false;

  async function load() {
    if (!libraryId) {
      stations = [];
      return;
    }
    const { data, error: err } = await api<RadioStation[]>(
      `/api/v1/radio/stations?library=${encodeURIComponent(libraryId)}`,
    );
    error = err;
    if (data) stations = data;
  }

  $effect(() => {
    void libraryId;
    stations = null;
    group = '';
    void load();
  });

  // A search result (L11) opens the list on its station, ready to play.
  let found: string | null = null;
  $effect(() => {
    const want = page.url.searchParams.get('station');
    if (!stations || !want || found === want) return;
    found = want;
    void tick().then(() => document.getElementById(`station-${want}`)?.focus());
  });

  // What stations play changes as people listen: reload every minute.
  const listTimer = setInterval(() => void load(), 60_000);

  async function toggleStar(s: RadioStation) {
    const { status, error: err } = await api<null>(`/api/v1/radio/stations/${s.id}/favourite`, {
      method: s.favourite ? 'DELETE' : 'PUT',
    });
    if (status === 204) {
      s.favourite = !s.favourite;
      if (playing?.id === s.id) playing.favourite = s.favourite;
    } else error = err ?? 'Could not change that favourite.';
  }

  // ------------------------------------------------------------ reports

  /** A session report for the station playing now. Never rejects. */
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
    })
      .then(({ status, data }) => {
        if (info?.channel_id !== sentFor) return;
        if (kind === 'start' && data) sessionId = data.session_id;
        if (kind === 'progress' && status === 409) onStoppedByAdmin();
      })
      .catch(() => {});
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
    problem = 'An administrator stopped this station for you.';
  }

  // ------------------------------------------------------------ the stream

  function detach() {
    hls?.destroy();
    hls = null;
    if (audio) {
      audio.pause();
      audio.removeAttribute('src');
      audio.load();
    }
    paused = true;
  }

  function attach(p: LivePlaybackInfo) {
    if (!audio) return;
    if (Hls.isSupported()) {
      hls = new Hls({ liveSyncDurationCount: 2, liveDurationInfinity: true, ...(tv ? TV_BUFFER : {}) });
      hls.on(Hls.Events.ERROR, (_e, data) => {
        if (data.fatal) void streamLost();
      });
      hls.loadSource(p.stream_url);
      hls.attachMedia(audio);
    } else if (audio.canPlayType('application/vnd.apple.mpegurl')) {
      audio.src = p.stream_url;
    } else {
      problem = 'This browser cannot play HLS streams.';
      return;
    }
    void audio.play().catch(() => {
      paused = true;
    });
  }

  async function ask(id: string): Promise<LivePlaybackInfo | string> {
    const { status, data, error: err } = await api<LivePlaybackInfo>(
      `/api/v1/livetv/channels/${id}/playback-info?client=web`,
    );
    return data ?? refusalText(status, err);
  }

  async function pollTitle() {
    if (!playing) return;
    const id = playing.id;
    const { data } = await api<RadioNowPlaying>(`/api/v1/radio/stations/${id}/now-playing`);
    if (playing?.id === id) nowPlaying = nowPlayingText(data);
  }

  /** Play a station: stop the one playing (its stopped report goes
   *  first), then ask for this one. */
  async function tune(s: RadioStation) {
    const gen = ++generation;
    stopReports();
    detach();
    if (titleTimer) clearInterval(titleTimer);
    titleTimer = null;
    playing = s;
    info = null;
    problem = null;
    stoppedByAdmin = false;
    nowPlaying = nowPlayingText(s.now_playing);
    tuning = true;
    const got = await ask(s.id);
    if (gen !== generation || destroyed) return;
    tuning = false;
    if (typeof got === 'string') {
      problem = got;
      return;
    }
    info = got;
    attach(got);
    void pollTitle();
    titleTimer = setInterval(() => void pollTitle(), NOW_PLAYING_POLL_MS);
  }

  /** The stream went away: ask once more (at most once a minute). */
  async function streamLost() {
    if (destroyed || stoppedByAdmin || !playing) return;
    const gen = generation;
    if (reported) {
      await report('progress');
      if (stoppedByAdmin || gen !== generation || destroyed) return;
    }
    stopReports();
    detach();
    if (!mayRestart(lastRestart, Date.now())) {
      problem = 'The station stopped playing.';
      return;
    }
    lastRestart = Date.now();
    tuning = true;
    const got = await ask(playing.id);
    if (gen !== generation || destroyed) return;
    tuning = false;
    if (typeof got === 'string') {
      problem = got;
      return;
    }
    info = got;
    attach(got);
  }

  function stop() {
    generation++;
    stopReports();
    detach();
    if (titleTimer) clearInterval(titleTimer);
    titleTimer = null;
    playing = null;
    info = null;
    problem = null;
    tuning = false;
  }

  function onPlaying() {
    paused = false;
    problem = null;
    if (!reported) void report('start');
    if (!progressTimer) progressTimer = setInterval(() => void report('progress'), PROGRESS_MS);
  }

  function togglePause() {
    if (!audio || !info) return;
    if (audio.paused) void audio.play().catch(() => {});
    else audio.pause();
  }

  $effect(() => {
    if (!audio) return;
    audio.volume = volume;
    audio.muted = muted;
  });

  onDestroy(() => {
    destroyed = true;
    clearInterval(listTimer);
    if (titleTimer) clearInterval(titleTimer);
    stopReports();
    hls?.destroy();
  });
</script>

<svelte:head><title>{library ? `${library.name} · Radio` : 'Radio'} · Parlour</title></svelte:head>

<div class="head">
  <h1>{library?.name ?? 'Radio'}</h1>
  {#if groups.length > 1}
    <label class="group">
      Group
      <select bind:value={group}>
        <option value="">All</option>
        {#each groups as g (g)}<option value={g}>{g}</option>{/each}
      </select>
    </label>
  {/if}
</div>

{#if error}
  <p class="error" role="alert">{error}</p>
{/if}

{#snippet stationRow(s: RadioStation)}
  {@const title = nowPlayingText(s.now_playing)}
  <li class="station" class:hidden-st={s.hidden} class:on={playing?.id === s.id}>
    <button
      type="button"
      class="tune"
      id={`station-${s.id}`}
      onclick={() => void tune(s)}
      aria-label={`Listen to ${s.name}`}
    >
      <span class="logo">
        {#if s.logo_url}
          <img src={s.logo_url} alt="" loading="lazy" />
        {:else}
          <span class="initial" aria-hidden="true">{s.name.slice(0, 1)}</span>
        {/if}
      </span>
      <span class="what">
        <span class="name">
          {s.number ? `${s.number} ` : ''}{s.name}
          {#if s.hidden}<span class="chip">Hidden</span>{/if}
        </span>
        <span class="dim small">
          {#if title}♪ {title}{:else}{s.group ?? ''}{/if}
        </span>
      </span>
    </button>
    <button
      type="button"
      class="star"
      class:starred={s.favourite}
      aria-pressed={s.favourite}
      aria-label={s.favourite ? `Unstar ${s.name}` : `Star ${s.name}`}
      title={s.favourite ? 'Remove from favourites' : 'Add to favourites'}
      onclick={() => void toggleStar(s)}>{s.favourite ? '★' : '☆'}</button
    >
  </li>
{/snippet}

{#if !libraryId}
  <p class="dim">No radio library is shared with this profile.</p>
{:else if stations === null}
  <p class="dim">Loading…</p>
{:else if stations.length === 0}
  <p class="dim">No stations yet.</p>
{:else}
  {#if sections.favourites.length > 0}
    <h2>Favourites</h2>
    <ul class="stations" data-testid="favourites">
      {#each sections.favourites as s (s.id)}{@render stationRow(s)}{/each}
    </ul>
  {/if}
  <h2>All stations</h2>
  <ul class="stations" data-testid="all-stations">
    {#each sections.all as s (s.id)}{@render stationRow(s)}{/each}
  </ul>
{/if}

<!-- The player bar: no picture, so no player page. -->
<audio
  bind:this={audio}
  onplaying={onPlaying}
  onpause={() => (paused = true)}
  onended={() => void streamLost()}
></audio>
{#if playing}
  <div class="bar" role="region" aria-label="Now playing">
    <span class="logo">
      {#if playing.logo_url}
        <img src={playing.logo_url} alt="" />
      {:else}
        <span class="initial" aria-hidden="true">{playing.name.slice(0, 1)}</span>
      {/if}
    </span>
    <div class="what">
      <span class="name">{playing.name}</span>
      <span class="dim small" data-testid="bar-status">
        {#if tuning}
          Tuning…
        {:else if problem}
          <span class="error-text">{problem}</span>
        {:else if nowPlaying}
          ♪ {nowPlaying}
        {:else}
          Live
        {/if}
      </span>
    </div>
    <div class="controls">
      {#if problem && !tuning}
        <button type="button" class="btn small" onclick={() => playing && void tune(playing)}
          >Try again</button
        >
      {:else}
        <button
          type="button"
          class="btn small"
          disabled={!info}
          onclick={togglePause}
          aria-label={paused ? 'Play' : 'Pause'}>{paused ? '▶' : '❚❚'}</button
        >
      {/if}
      <button type="button" class="btn small" onclick={stop} aria-label="Stop">■</button>
      <button
        type="button"
        class="btn small"
        onclick={() => (muted = !muted)}
        aria-label={muted ? 'Unmute' : 'Mute'}>{muted ? '🔇' : '🔊'}</button
      >
      <input
        type="range"
        min="0"
        max="1"
        step="0.05"
        bind:value={volume}
        aria-label="Volume"
      />
    </div>
  </div>
{/if}

<style>
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.6rem 1.2rem;
    margin-bottom: 1rem;
  }
  h1 {
    margin: 0;
  }
  h2 {
    font-size: 1.05rem;
    margin: 1.2rem 0 0.5rem;
  }
  .group {
    display: flex;
    gap: 0.4rem;
    align-items: center;
    color: var(--text-dim);
  }
  .group select {
    background: var(--bg-raise);
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    padding: 0.3rem 0.5rem;
  }
  .stations {
    list-style: none;
    margin: 0;
    padding: 0 0 5rem;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(18rem, 1fr));
    gap: 0.5rem;
  }
  .station {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    background: var(--bg-card);
    border: 1px solid var(--line);
    border-radius: var(--radius);
    padding: 0.4rem;
  }
  .station.on {
    border-color: var(--accent);
  }
  .hidden-st {
    opacity: 0.7;
  }
  .tune {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 0.7rem;
    text-align: left;
    background: none;
    border: 0;
    border-radius: 0.5rem;
    padding: 0.2rem 0.4rem;
    cursor: pointer;
    color: inherit;
  }
  .tune:hover .name {
    color: var(--accent);
  }
  .logo {
    flex: none;
    width: 3rem;
    height: 3rem;
    display: grid;
    place-items: center;
    background: var(--bg);
    border-radius: 0.4rem;
    overflow: hidden;
  }
  .logo img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
  }
  .initial {
    font-weight: 700;
    color: var(--text-dim);
  }
  .what {
    display: grid;
    min-width: 0;
  }
  .name {
    font-weight: 600;
    display: flex;
    gap: 0.4rem;
    align-items: center;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .small {
    font-size: 0.85rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .star {
    flex: none;
    background: none;
    border: 0;
    font-size: 1.3rem;
    color: var(--text-dim);
    cursor: pointer;
    padding: 0.2rem 0.4rem;
  }
  .star.starred {
    color: var(--accent);
  }
  .bar {
    position: fixed;
    left: 0;
    right: 0;
    bottom: var(--music-bar, 0);
    z-index: 20;
    display: flex;
    align-items: center;
    gap: 0.8rem;
    padding: 0.6rem 1rem;
    background: var(--bg-raise);
    border-top: 1px solid var(--line);
  }
  .bar .what {
    flex: 1;
  }
  .controls {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }
  .controls input[type='range'] {
    width: 6rem;
  }
  .error-text {
    color: var(--danger);
  }
</style>
