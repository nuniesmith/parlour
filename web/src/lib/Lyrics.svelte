<script lang="ts">
  // What the song says (D153), in the music bar. Timed lyrics mark the
  // line being sung, play from any line pressed, and follow the song until
  // they are scrolled by hand, as a transcript does (`Transcript.svelte`).
  import { api } from './api';
  import { passageAt, type Passage } from './transcripts';

  let {
    song,
    position,
    onseek,
  }: {
    song: string;
    /** The playhead, in milliseconds. */
    position: number;
    onseek: (ms: number) => void;
  } = $props();

  type Line = Pick<Passage, 'start_ms' | 'text'>;

  let lines = $state.raw<Line[] | null>(null);
  let error = $state<string | null>(null);
  let follow = $state(true);
  let box = $state<HTMLElement | null>(null);

  const timed = $derived(!!lines?.some((l) => l.start_ms !== null));
  const current = $derived(lines ? passageAt(lines, position) : -1);

  $effect(() => {
    const id = song;
    lines = null;
    error = null;
    follow = true;
    void (async () => {
      const { data, error: err } = await api<{ passages: Line[] }>(
        `/api/v1/music/tracks/${id}/lyrics`,
      ).catch(() => ({ data: null, error: null }));
      if (id !== song) return;
      if (data) lines = data.passages;
      else error = err ?? 'Could not load the lyrics.';
    })();
  });

  let shown = false;
  $effect(() => {
    if (!box || !lines) {
      shown = false;
      return;
    }
    if (!timed || !follow) return;
    const row = box.children[Math.max(0, current)] as HTMLElement | undefined;
    if (!row) return;
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    box.scrollTo({
      top: row.offsetTop - box.clientHeight / 3,
      behavior: shown && !still ? 'smooth' : 'auto',
    });
    shown = true;
  });

  const SCROLL_KEYS = ['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown', 'Home', 'End', ' '];

  function onKey(e: KeyboardEvent) {
    if (e.target === box && SCROLL_KEYS.includes(e.key)) follow = false;
  }

  /** The scrollbar is the only part of the box that isn't a line. */
  function onPointerDown(e: PointerEvent) {
    if (e.target === box) follow = false;
  }
</script>

<div class="head">
  <h2 id="lyrics-heading">Lyrics</h2>
  {#if timed}
    <button class="btn small" type="button" aria-pressed={follow} onclick={() => (follow = !follow)}
      >Follow the song</button
    >
  {/if}
</div>
{#if error}
  <p class="error" role="alert">{error}</p>
{:else if !lines}
  <p class="dim">Loading…</p>
{:else if lines.length === 0}
  <p class="dim">This song has no lyrics.</p>
{:else}
  <!-- Focusable so that the keyboard can scroll it in every browser. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="box"
    role="group"
    aria-labelledby="lyrics-heading"
    tabindex="0"
    bind:this={box}
    onwheel={() => (follow = false)}
    ontouchmove={() => (follow = false)}
    onkeydown={onKey}
    onpointerdown={onPointerDown}
  >
    {#each lines as line, i (i)}
      {#if line.start_ms === null}
        <p>{line.text}</p>
      {:else}
        <button
          type="button"
          class="line"
          class:sung={i < current}
          aria-current={i === current ? 'true' : undefined}
          aria-label={line.text ? undefined : 'No words here'}
          onclick={() => {
            follow = true;
            onseek(line.start_ms ?? 0);
          }}>{line.text || '♪'}</button
        >
      {/if}
    {/each}
  </div>
{/if}

<style>
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    margin: 0.4rem 0;
  }
  h2 {
    margin: 0;
    font-size: 1rem;
  }
  .head .btn {
    font-size: 0.85rem;
  }
  .head .btn[aria-pressed='true'] {
    color: var(--accent);
    border-color: var(--accent);
  }
  .box {
    position: relative;
    max-height: min(22rem, 45vh);
    overflow-y: auto;
    overscroll-behavior: contain;
    font-size: 1.1rem;
    line-height: 1.5;
  }
  p {
    margin: 0;
    min-height: 1.5em;
    overflow-wrap: anywhere;
  }
  .line {
    display: block;
    width: 100%;
    padding: 0.3rem 0.5rem;
    background: none;
    border: 0;
    border-radius: 0.5rem;
    color: var(--text);
    font: inherit;
    text-align: left;
    overflow-wrap: anywhere;
    cursor: pointer;
  }
  .line:hover {
    background: var(--bg-card);
  }
  .sung {
    color: var(--text-dim);
  }
  .line[aria-current] {
    color: var(--accent);
    font-weight: 600;
  }
</style>
