<script lang="ts">
  // A titled row of tiles that scrolls sideways to the page's edges. A
  // mouse has no way to do that, so it gets two buttons beside the title.
  import type { Snippet } from 'svelte';

  let {
    title,
    href = null,
    children,
  }: {
    title: string;
    /** When set, the heading links here (e.g. the library's grid). */
    href?: string | null;
    children: Snippet;
  } = $props();

  let track = $state<HTMLElement | null>(null);
  let before = $state(false);
  let after = $state(false);

  function look() {
    if (!track) return;
    before = track.scrollLeft > 4;
    after = track.scrollLeft + track.clientWidth < track.scrollWidth - 4;
  }

  // Tiles come and go, and the window changes size.
  $effect(() => {
    if (!track) return;
    const size = new ResizeObserver(look);
    size.observe(track);
    const tiles = new MutationObserver(look);
    tiles.observe(track, { childList: true });
    return () => {
      size.disconnect();
      tiles.disconnect();
    };
  });

  function turn(way: 1 | -1) {
    track?.scrollBy({ left: way * track.clientWidth * 0.8, behavior: 'smooth' });
  }
</script>

<section class="shelf" aria-label={title}>
  <header>
    <h2>
      {#if href}<a {href}>{title} <span aria-hidden="true">›</span></a>{:else}{title}{/if}
    </h2>
    {#if before || after}
      <!-- For a mouse only: the keyboard goes from tile to tile. -->
      <div class="turn" aria-hidden="true">
        <button type="button" tabindex="-1" disabled={!before} onclick={() => turn(-1)}>‹</button>
        <button type="button" tabindex="-1" disabled={!after} onclick={() => turn(1)}>›</button>
      </div>
    {/if}
  </header>
  <div class="track" bind:this={track} onscroll={look}>
    {@render children()}
  </div>
</section>

<style>
  .shelf {
    margin: 1.6rem 0;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    min-height: 1.9rem;
    margin-bottom: 0.45rem;
  }
  h2 {
    font-size: 1.15rem;
    margin: 0;
  }
  a:hover,
  a:focus-visible {
    color: var(--accent);
  }
  .turn {
    display: none;
    gap: 0.4rem;
  }
  button {
    width: 1.9rem;
    height: 1.9rem;
    padding: 0 0 0.2rem;
    border: 0;
    border-radius: 50%;
    background: var(--bg-card);
    color: var(--text);
    font-size: 1.2rem;
    line-height: 1;
    cursor: pointer;
  }
  button:hover:enabled {
    background: var(--line);
  }
  button:disabled {
    opacity: 0.4;
    cursor: default;
  }
  /* To the page's edges, with room above for the focus ring. */
  .track {
    display: flex;
    gap: 1rem;
    margin: 0 calc(-1 * var(--side));
    padding: 0.35rem var(--side) 0.4rem;
    overflow-x: auto;
    scroll-snap-type: x proximity;
    scroll-padding-inline: var(--side);
    scrollbar-width: none;
  }
  @media (hover: hover) and (pointer: fine) {
    .turn {
      display: flex;
    }
  }
  @media (max-width: 640px) {
    .track {
      gap: 0.8rem;
    }
  }
</style>
