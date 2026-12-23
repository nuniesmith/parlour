<script lang="ts">
  // P2.0-2 (UI-AUDIO-REFERENCE §2.5): what an episode says, passage by
  // passage. A timed transcript marks the passage being spoken, plays
  // from any time pressed, and follows playback inside its own box, so
  // the page itself never moves. Scrolling the box by hand stops the
  // following until it is asked for again.
  import { untrack } from 'svelte';
  import { api } from '$lib/api';
  import {
    passageAt,
    pickTranscript,
    type ListedTranscript,
    type Passage,
    type TranscriptText,
  } from '$lib/transcripts';
  import { formatDurationMs } from '$lib/types';

  let {
    transcripts,
    position,
    wanted = null,
    passage = null,
    onseek,
  }: {
    transcripts: ListedTranscript[];
    /** The playhead, in milliseconds. */
    position: number;
    /** The transcript and passage a search found. */
    wanted?: string | null;
    passage?: number | null;
    onseek: (ms: number) => void;
  } = $props();

  const ready = $derived(transcripts.filter((t) => t.ready));
  let chosen = $state(
    untrack(() => pickTranscript(transcripts, wanted, navigator.languages)?.id ?? null),
  );
  let passages = $state.raw<Passage[] | null>(null);
  let error = $state<string | null>(null);
  let follow = $state(true);
  let box = $state<HTMLElement | null>(null);

  const timed = $derived(!!passages?.some((p) => p.start_ms !== null));
  const current = $derived(passages ? passageAt(passages, position) : -1);
  /** The passage a search found, while its transcript is the open one. */
  const found = $derived(chosen === wanted ? passage : null);

  $effect(() => {
    const id = chosen;
    passages = null;
    error = null;
    if (!id) return;
    void (async () => {
      const { data, error: err } = await api<TranscriptText>(`/api/v1/podcast-transcripts/${id}`);
      if (id !== chosen) return;
      if (data) passages = data.passages;
      else error = err ?? 'Could not load the transcript.';
    })();
  });

  function show(index: number, smooth: boolean) {
    const row = box?.querySelector<HTMLElement>(`[data-passage="${index}"]`);
    if (!box || !row) return;
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    box.scrollTo({
      top: row.offsetTop - box.clientHeight / 3,
      behavior: smooth && !still ? 'smooth' : 'auto',
    });
  }

  let shown = false;
  $effect(() => {
    if (!box || !passages) {
      shown = false;
      return;
    }
    if (!timed) {
      if (found !== null) show(found, false);
    } else if (follow && current >= 0) {
      show(current, shown);
      shown = true;
    }
  });

  const SCROLL_KEYS = ['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown', 'Home', 'End', ' '];

  function onKey(e: KeyboardEvent) {
    if (e.target === box && SCROLL_KEYS.includes(e.key)) follow = false;
  }

  /** The scrollbar is the only part of the box that isn't a passage. */
  function onPointerDown(e: PointerEvent) {
    if (e.target === box) follow = false;
  }

  function languageName(tag: string | null): string {
    if (!tag) return 'Unknown language';
    try {
      return new Intl.DisplayNames(undefined, { type: 'language' }).of(tag) ?? tag;
    } catch {
      return tag;
    }
  }
</script>

<section aria-labelledby="transcript-heading" data-testid="transcript">
  <div class="top">
    <h2 id="transcript-heading">Transcript</h2>
    {#if ready.length > 1}
      <select bind:value={chosen} aria-label="Transcript language">
        {#each ready as t (t.id)}
          <option value={t.id}>{languageName(t.language)}</option>
        {/each}
      </select>
    {/if}
    {#if timed}
      <button
        class="btn small follow"
        type="button"
        aria-pressed={follow}
        onclick={() => (follow = !follow)}>Follow playback</button
      >
    {/if}
  </div>
  {#if !ready.length}
    <p class="dim small">
      The feed lists a transcript for this episode, but Parlour doesn't have it yet.
    </p>
  {:else if error}
    <p class="error" role="alert">{error}</p>
  {:else if !passages}
    <p class="dim">Loading…</p>
  {:else}
    <!-- Focusable so that the keyboard can scroll it in every browser. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="box"
      class:timed
      role="group"
      aria-label="Transcript text"
      tabindex="0"
      bind:this={box}
      onwheel={() => (follow = false)}
      ontouchmove={() => (follow = false)}
      onkeydown={onKey}
      onpointerdown={onPointerDown}
    >
      {#each passages as p, i (i)}
        <div
          class="passage"
          class:current={i === current}
          class:found={!timed && i === found}
          data-passage={i}
          aria-current={i === current ? 'true' : undefined}
        >
          {#if p.start_ms !== null}
            {@const at = formatDurationMs(p.start_ms) || '0:00'}
            <button
              type="button"
              class="time"
              aria-label={`Play from ${at}`}
              onclick={() => {
                follow = true;
                onseek(p.start_ms ?? 0);
              }}>{at}</button
            >
          {/if}
          <div class="said">
            {#if p.speaker && p.speaker !== passages[i - 1]?.speaker}
              <p class="speaker">{p.speaker}</p>
            {/if}
            <p>{p.text}</p>
          </div>
        </div>
      {/each}
    </div>
  {/if}
</section>

<style>
  section {
    max-width: 720px;
    margin-bottom: 1.6rem;
  }
  .top {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.6rem;
    margin-bottom: 0.6rem;
  }
  h2 {
    font-size: 1.15rem;
    margin: 0;
  }
  select {
    background: var(--bg-raise);
    color: var(--text);
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    padding: 0.35rem 0.5rem;
    font: inherit;
    max-width: 14rem;
  }
  .follow {
    margin-left: auto;
  }
  .follow[aria-pressed='true'] {
    color: var(--accent);
    border-color: var(--accent);
  }
  .box {
    position: relative;
    max-height: 26rem;
    overflow-y: auto;
    overscroll-behavior: contain;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--bg-card);
    padding: 0.5rem;
    line-height: 1.5;
  }
  .passage {
    padding: 0.35rem 0.5rem;
    border-radius: 0.5rem;
    overflow-wrap: anywhere;
  }
  .timed .passage {
    display: grid;
    grid-template-columns: 4rem minmax(0, 1fr);
    gap: 0.5rem;
  }
  .timed .said {
    grid-column: 2;
  }
  .passage p {
    margin: 0;
  }
  .speaker {
    font-weight: 600;
    font-size: 0.85rem;
    color: var(--text-dim);
  }
  .time {
    align-self: start;
    min-height: 1.5rem;
    padding: 0;
    background: none;
    border: 0;
    border-radius: 0.3rem;
    color: var(--text-dim);
    font: inherit;
    font-size: 0.85rem;
    font-variant-numeric: tabular-nums;
    text-align: right;
    cursor: pointer;
  }
  .time:hover,
  .time:focus-visible {
    color: var(--accent);
    text-decoration: underline;
  }
  .current,
  .found {
    background: color-mix(in srgb, var(--accent) 16%, transparent);
  }
  .small {
    font-size: 0.85rem;
  }
</style>
