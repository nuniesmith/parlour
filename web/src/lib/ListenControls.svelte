<script lang="ts">
  // Speed, the sleep timer and the system's media controls (media keys,
  // a phone's lock screen) for the book and episode players. The page owns
  // the <audio> and its position; it calls `heard` as the audio plays and
  // `sleepsBefore` when a file ends.
  import {
    SLEEP_MINUTES,
    SPEEDS,
    savedSpeed,
    saveSpeed,
    sleepAfter,
    type Sleep,
  } from '$lib/listenControls';
  import { dropMediaKeys, hasMediaKeys, takeMediaKeys } from '$lib/mediaKeys.svelte';
  import { onDestroy, untrack } from 'svelte';
  import { formatDurationMs } from '$lib/types';

  let {
    audio,
    keptBy,
    playing,
    position,
    start,
    end,
    chaptered,
    back,
    title,
    subtitle,
    artwork,
    ontoggle,
    onseek,
  }: {
    audio: HTMLAudioElement | null;
    /** The book's or the show's id: speed is kept for it. */
    keptBy: string;
    playing: boolean;
    position: number;
    /** The chapter playing, or the whole length where there are none. */
    start: number;
    end: number;
    chaptered: boolean;
    /** Seconds the back button skips. */
    back: number;
    title: string;
    subtitle: string;
    artwork: string | null;
    ontoggle: () => void;
    onseek: (ms: number) => void;
  } = $props();

  let speed = $derived(savedSpeed(keptBy));
  let sleep = $state<Sleep>(null);
  let choice = $state('off');
  let lastHeard: number | null = null;

  // Loading a file puts the rate back to the default one, so both are set.
  $effect(() => {
    if (!audio) return;
    audio.defaultPlaybackRate = speed;
    audio.playbackRate = speed;
  });

  // The timer counts playing time only.
  $effect(() => {
    if (!playing) lastHeard = null;
  });

  function setSpeed(e: Event) {
    speed = Number((e.currentTarget as HTMLSelectElement).value);
    saveSpeed(keptBy, speed);
  }

  function setSleep() {
    if (choice === 'off') sleep = null;
    else if (choice === 'chapter') sleep = 'chapter';
    else sleep = { left: Number(choice) * 60_000 };
  }

  /** The audio played on to `at`; `chapterEnd` is where the chapter it was
   *  in ends. True when the sleep timer says to pause. */
  export function heard(at: number, chapterEnd: number): boolean {
    if (!playing) return false;
    const now = performance.now();
    const spent = lastHeard === null ? 0 : now - lastHeard;
    lastHeard = now;
    const after = sleepAfter(sleep, spent, at, chapterEnd);
    sleep = after.sleep;
    if (sleep === null) choice = 'off';
    return after.stop;
  }

  /** A file ended and the next starts at `next`: true when the sleep timer
   *  was waiting for the chapter that ended with it. */
  export function sleepsBefore(next: number): boolean {
    if (sleep !== 'chapter' || next < end - 1000) return false;
    sleep = null;
    choice = 'off';
    return true;
  }

  // Opening a book's page must not take the keys from music that plays on.
  const me = Symbol('listen');
  $effect(() => {
    if (playing) untrack(() => takeMediaKeys(me));
  });
  onDestroy(() => dropMediaKeys(me));

  $effect(() => {
    if (!('mediaSession' in navigator) || !hasMediaKeys(me)) return;
    navigator.mediaSession.metadata = new MediaMetadata({
      title,
      artist: subtitle,
      artwork: artwork ? [{ src: artwork }] : [],
    });
  });

  $effect(() => {
    if (!('mediaSession' in navigator) || !hasMediaKeys(me)) return;
    navigator.mediaSession.playbackState = playing ? 'playing' : 'paused';
  });

  $effect(() => {
    if (!('mediaSession' in navigator) || !hasMediaKeys(me)) return;
    const duration = (end - start) / 1000;
    if (!(duration > 0) || !Number.isFinite(duration)) return;
    navigator.mediaSession.setPositionState({
      duration,
      position: Math.min(duration, Math.max(0, (position - start) / 1000)),
      playbackRate: speed,
    });
  });

  $effect(() => {
    if (!('mediaSession' in navigator) || !hasMediaKeys(me)) return;
    const media = navigator.mediaSession;
    const handlers: [MediaSessionAction, MediaSessionActionHandler][] = [
      ['play', () => !playing && ontoggle()],
      ['pause', () => playing && ontoggle()],
      ['seekbackward', () => onseek(position - back * 1000)],
      ['seekforward', () => onseek(position + 30_000)],
      ['seekto', (d) => d.seekTime !== undefined && onseek(start + d.seekTime * 1000)],
    ];
    for (const [action, handler] of handlers) media.setActionHandler(action, handler);
  });
</script>

<div class="listen">
  <label>
    Speed
    <select value={speed} onchange={setSpeed}>
      {#each SPEEDS as s (s)}<option value={s}>{s}×</option>{/each}
    </select>
  </label>
  <label>
    Sleep timer
    <select bind:value={choice} onchange={setSleep}>
      <option value="off">Off</option>
      {#each SLEEP_MINUTES as m (m)}<option value={String(m)}>{m} minutes</option>{/each}
      <option value="chapter">{chaptered ? 'End of chapter' : 'At the end'}</option>
    </select>
  </label>
  {#if sleep !== null && sleep !== 'chapter'}
    <span class="dim" data-testid="sleep-left">Pauses in {formatDurationMs(sleep.left) || '0:00'}</span>
  {/if}
</div>

<style>
  .listen {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.6rem 1.2rem;
    margin-top: 0.8rem;
    font-size: 0.9rem;
  }
  .listen span {
    font-variant-numeric: tabular-nums;
  }
  select {
    margin-left: 0.35rem;
    background: var(--bg-raise);
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    padding: 0.35rem 0.5rem;
    color: var(--text);
    font: inherit;
  }
</style>
